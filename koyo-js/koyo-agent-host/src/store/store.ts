import { Database } from "bun:sqlite";
import { z } from "zod";

import {
  CliChatId,
  type MessageId,
  type RequestId,
  type RunId,
  ThreadId,
} from "../protocol/ids";
import type { Rows } from "../protocol/methods";
import { Item, ProviderId, Request, Run, Thread } from "../protocol/model";
import { MIGRATIONS } from "./migrations";

/** What one step of a thread's actor changed. */
export interface Change {
  readonly thread: Thread | null;
  readonly runs: readonly Run[];
  readonly items: readonly Item[];
  readonly requests: readonly Request[];
}

/** A change as written: its rows stamped with the thread's change number, `seq`. */
interface Committed extends Change {
  readonly seq: number;
}

const DataRow = z.object({ data: z.string() });
const HeadRow = z.object({ head: z.int() });
const VersionRow = z.object({ user_version: z.int() });
const IdRow = z.object({ id: ThreadId });
const LastRow = z.object({ last: z.int().nullable() });
const FileRow = z.object({ file: z.string() });
const SaidRow = z.object({ ordinal: z.int(), text: z.string() });
const CliChatRow = z.object({ provider: ProviderId, conversation: z.string().nullable() });
export type CliChatRow = z.infer<typeof CliChatRow>;
const CliChatInRow = CliChatRow.extend({ id: CliChatId });
export type CliChatInRow = z.infer<typeof CliChatInRow>;
const CliChatFolderRow = z.object({ id: CliChatId, cwd: z.string() });
const MoveHoldRow = z.object({ cwd: z.string(), move: z.string(), held: z.int() });

/** A move's hold of the chats of folder `cwd`, and whether it's taken. */
export interface MoveHold {
  readonly cwd: string;
  readonly move: string;
  readonly held: boolean;
}
/** The kinds of item that say something: the person's messages and the agent's replies. */
const SPOKEN = "('user_message', 'assistant_text')";

/** What a thread is doing, as `Store.state` reads it. */
export interface State {
  readonly unsettled: readonly Run[];
  readonly ended: Run | undefined;
  readonly pending: readonly Request[];
}

/** How a row is written: as a step changes it, or as another host had it, refusing one here. */
type Verb = "INSERT OR REPLACE" | "INSERT";

/** A row as stored, and the bytes it's stored as. */
export interface Stored<T> {
  readonly row: T;
  readonly bytes: number;
}

/** What was said last in a thread, the person's message or the agent's reply, and where. */
export interface Said {
  readonly ordinal: number;
  readonly text: string;
}

export class Store {
  readonly #db: Database;

  private constructor(db: Database) {
    this.#db = db;
  }

  /** Opens the store at `path` (`:memory:` for a store of its own), migrated to now. */
  static open(path: string): Store {
    const db = new Database(path, { create: true, strict: true });
    db.run("PRAGMA journal_mode = WAL");
    db.run("PRAGMA synchronous = NORMAL");
    db.run("PRAGMA foreign_keys = ON");
    db.run("PRAGMA busy_timeout = 5000");
    migrate(db);
    return new Store(db);
  }

  close(): void {
    this.#db.close();
  }

  /** Every thread, newest first. */
  threads(): Thread[] {
    const rows = this.#db.query("SELECT data FROM threads ORDER BY updated_at DESC").all();
    return rows.map((row) => decode(Thread, row));
  }

  /** Every thread lists show, newest first: not a subagent's, which shows where it started. */
  chats(): Thread[] {
    const sql = `SELECT data FROM threads WHERE ${SUBAGENT_OF} IS NULL ORDER BY updated_at DESC`;
    return this.#db.query(sql).all().map((row) => decode(Thread, row));
  }

  thread(id: ThreadId): Thread | undefined {
    const row = this.#db.query("SELECT data FROM threads WHERE id = ?").get(id);
    return row === null ? undefined : decode(Thread, row);
  }

  /** The threads of the subagents `id` started. */
  children(id: ThreadId): ThreadId[] {
    const sql = `SELECT id FROM threads WHERE ${SUBAGENT_OF} = ?`;
    return this.#db.query(sql).all(id).map((row) => IdRow.parse(row).id);
  }

  /** The thread's latest change number, or 0 for a thread that isn't stored. */
  head(id: ThreadId): number {
    const row = this.#db.query("SELECT head FROM threads WHERE id = ?").get(id);
    return row === null ? 0 : HeadRow.parse(row).head;
  }

  /** The thread's latest `count` runs, queued ones among them, with their rows. */
  latest(id: ThreadId, count: number): Rows {
    return this.#page(this.#query(Run, `${SHOWN_RUNS} ORDER BY id DESC LIMIT ?`, id, count));
  }

  /** The `count` runs sent before run `before`, with their rows. */
  before(id: ThreadId, before: RunId, count: number): Rows {
    const runs = `${SHOWN_RUNS} AND id < ? ORDER BY id DESC LIMIT ?`;
    return this.#page(this.#query(Run, runs, id, before, count));
  }

  /** The rows that changed after change number `since`. */
  since(id: ThreadId, since: number): Rows {
    return {
      runs: this.#query(Run, `${RUNS} AND seq > ? ORDER BY id`, id, since),
      items: this.#query(Item, `${ITEMS} AND seq > ? ORDER BY ordinal`, id, since),
      requests: this.#query(Request, `${REQUESTS} AND seq > ? ORDER BY id`, id, since),
    };
  }

  /** Run `from` and those after it, unless they're removed, oldest first. */
  runsFrom(id: ThreadId, from: RunId): Run[] {
    return this.#query(Run, `${SHOWN_RUNS} AND id >= ? ORDER BY id`, id, from);
  }

  /** The threads of the subagents `id` started whose rows are gone from it. */
  orphans(id: ThreadId): ThreadId[] {
    const sql = `SELECT id FROM threads WHERE ${SUBAGENT_OF} = ? AND NOT EXISTS
      (SELECT 1 FROM items WHERE items.id = json_extract(threads.data, '$.parent.itemId'))`;
    return this.#db.query(sql).all(id).map((row) => IdRow.parse(row).id);
  }

  /** Writes what one actor step changed, as one transaction, and returns it stamped. */
  commit(id: ThreadId, change: Partial<Change>): Committed {
    return this.#db.transaction((): Committed => {
      const seq = this.head(id) + 1;
      const given = change.thread ?? null;
      const thread = given === null ? null : { ...given, seq };
      if (thread === null) {
        this.#db.query("UPDATE threads SET head = ? WHERE id = ?").run(seq, id);
      } else {
        this.#db
          .query(
            `INSERT INTO threads (id, cwd, head, updated_at, data) VALUES (?, ?, ?, ?, ?)
             ON CONFLICT (id) DO UPDATE SET
               cwd = excluded.cwd, head = excluded.head,
               updated_at = excluded.updated_at, data = excluded.data`,
          )
          .run(id, thread.cwd, seq, thread.updatedAt, JSON.stringify(thread));
      }
      const runs = (change.runs ?? []).map((run) => ({ ...run, seq }));
      const items = (change.items ?? []).map((item) => ({ ...item, seq }));
      const requests = (change.requests ?? []).map((request) => ({ ...request, seq }));
      this.#putRuns("INSERT OR REPLACE", id, runs);
      for (const run of runs.filter((each) => each.status === "removed")) {
        this.#db.query("DELETE FROM items WHERE thread_id = ? AND run_id = ?").run(id, run.id);
        this.#db.query("DELETE FROM requests WHERE thread_id = ? AND run_id = ?").run(id, run.id);
      }
      this.#putItems("INSERT OR REPLACE", id, items);
      this.#putRequests("INSERT OR REPLACE", id, requests);
      return { seq, thread, runs, items, requests };
    }).immediate();
  }

  /** Writes thread `thread` as another host had it, at change `head`; refuses one it has. */
  takeThread(thread: Thread, head: number): void {
    const sql = "INSERT INTO threads (id, cwd, head, updated_at, data) VALUES (?, ?, ?, ?, ?)";
    this.#db.query(sql).run(thread.id, thread.cwd, head, thread.updatedAt, JSON.stringify(thread));
  }

  /** Writes rows of thread `id` as another host had them, in one transaction: none it has. */
  takeRows(id: ThreadId, rows: Rows): void {
    this.#db.transaction(() => {
      this.#putRuns("INSERT", id, rows.runs);
      this.#putItems("INSERT", id, rows.items);
      this.#putRequests("INSERT", id, rows.requests);
    }).immediate();
  }

  /** Writes runs of thread `id` with `verb`, each with the change number it carries. */
  #putRuns(verb: Verb, id: ThreadId, runs: readonly Run[]): void {
    const put = this.#db.query(
      `${verb} INTO runs (id, thread_id, status, message_id, seq, data) VALUES (?, ?, ?, ?, ?, ?)`,
    );
    for (const run of runs) {
      put.run(run.id, id, run.status, run.prompt.messageId, run.seq, JSON.stringify(run));
    }
  }

  /** Writes items of thread `id` with `verb`, each with the change number it carries. */
  #putItems(verb: Verb, id: ThreadId, items: readonly Item[]): void {
    const put = this.#db.query(
      `${verb} INTO items (id, thread_id, run_id, ordinal, message_id, seq, data)
       VALUES (?, ?, ?, ?, ?, ?, ?)`,
    );
    for (const item of items) {
      const message = item.kind === "user_message" ? item.payload.messageId : null;
      put.run(item.id, id, item.runId, item.ordinal, message, item.seq, JSON.stringify(item));
    }
  }

  /** Writes requests of thread `id` with `verb`, each with the change number it carries. */
  #putRequests(verb: Verb, id: ThreadId, requests: readonly Request[]): void {
    const put = this.#db.query(
      `${verb} INTO requests (id, thread_id, run_id, status, seq, data) VALUES (?, ?, ?, ?, ?, ?)`,
    );
    for (const request of requests) {
      const data = JSON.stringify(request);
      put.run(request.id, id, request.runId, request.status, request.seq, data);
    }
  }

  /** Every thread in folder `cwd`, subagents' among them, oldest first. */
  threadsIn(cwd: string): Thread[] {
    const rows = this.#db.query("SELECT data FROM threads WHERE cwd = ? ORDER BY id").all(cwd);
    return rows.map((row) => decode(Thread, row));
  }

  /** Thread `id`'s runs after run `after`, or from its first, by id, `count` at most. */
  runsAfter(id: ThreadId, after: string | null, count: number): Stored<Run>[] {
    return this.#stored(Run, `${RUNS} AND id > ? ORDER BY id LIMIT ?`, id, after ?? "", count);
  }

  /** Thread `id`'s items after item `after`, or from its first, by id, `count` at most. */
  itemsAfter(id: ThreadId, after: string | null, count: number): Stored<Item>[] {
    return this.#stored(Item, `${ITEMS} AND id > ? ORDER BY id LIMIT ?`, id, after ?? "", count);
  }

  /** Thread `id`'s requests after request `after`, or from its first, by id, `count` at most. */
  requestsAfter(id: ThreadId, after: string | null, count: number): Stored<Request>[] {
    const sql = `${REQUESTS} AND id > ? ORDER BY id LIMIT ?`;
    return this.#stored(Request, sql, id, after ?? "", count);
  }

  /** The files the messages of the threads in folder `cwd` attach, in the attachments folder. */
  attachmentsIn(cwd: string): string[] {
    const sql = `SELECT DISTINCT file FROM (${ATTACHED})
      WHERE thread_id IN (SELECT id FROM threads WHERE cwd = ?) ORDER BY file`;
    return this.#db.query(sql).all(cwd).map((row) => FileRow.parse(row).file);
  }

  /**
   * What a thread is doing: its runs not yet settled (queued ones among them), the latest
   * one that ran and ended, and the requests that wait for the person.
   */
  state(id: ThreadId): State {
    const last = "json_extract(data, '$.endedAt') DESC, id DESC";
    const latest = `${RUNS} AND status IN ${ENDED} ORDER BY ${last} LIMIT 1`;
    const ended = this.#query(Run, latest, id);
    return {
      unsettled: this.#query(Run, `${RUNS} AND status IN ${UNSETTLED} ORDER BY id`, id),
      ended: ended.at(0),
      pending: this.#query(Request, `${REQUESTS} AND status = 'pending' ORDER BY id`, id),
    };
  }

  /** What was said last in the thread: its latest message of the person's or reply with text. */
  said(id: ThreadId): Said | null {
    const sql = `SELECT ordinal, json_extract(data, '$.payload.text') AS text FROM items
      WHERE thread_id = ? AND json_extract(data, '$.kind') IN ${SPOKEN}
      AND json_extract(data, '$.payload.text') != '' ORDER BY ordinal DESC LIMIT 1`;
    const row = this.#db.query(sql).get(id);
    return row === null ? null : SaidRow.parse(row);
  }

  /** The place in the timeline the thread's next item takes. */
  nextOrdinal(id: ThreadId): number {
    const sql = "SELECT MAX(ordinal) AS last FROM items WHERE thread_id = ?";
    const { last } = LastRow.parse(this.#db.query(sql).get(id));
    return last === null ? 0 : last + 1;
  }

  /** The run message `messageId` made, if it made one: a send repeated is answered from it. */
  runOf(id: ThreadId, messageId: MessageId): Run | undefined {
    const sql = `${RUNS} AND message_id = ?`;
    return this.#query(Run, sql, id, messageId).at(0);
  }

  run(id: ThreadId, runId: RunId): Run | undefined {
    return this.#query(Run, `${RUNS} AND id = ?`, id, runId).at(0);
  }

  /** The item of message `messageId`, once it started a run or joined one. */
  userMessage(id: ThreadId, messageId: MessageId): Item | undefined {
    const sql = `${ITEMS} AND message_id = ?`;
    return this.#query(Item, sql, id, messageId).at(0);
  }

  /** The thread's items not yet settled, in timeline order. */
  openItems(id: ThreadId): Item[] {
    const open = "json_extract(data, '$.status') IN ('pending', 'running')";
    return this.#query(Item, `${ITEMS} AND ${open} ORDER BY ordinal`, id);
  }

  request(id: ThreadId, requestId: RequestId): Request | undefined {
    return this.#query(Request, `${REQUESTS} AND id = ?`, id, requestId).at(0);
  }

  /** The files the thread's messages attach, in the attachments folder. */
  attachments(id: ThreadId): string[] {
    const sql = `SELECT DISTINCT file FROM (${ATTACHED}) WHERE thread_id = ?`;
    return this.#db.query(sql).all(id).map((row) => FileRow.parse(row).file);
  }

  /** The files any message attaches, in the attachments folder. */
  allAttachments(): Set<string> {
    const rows = this.#db.query(`SELECT DISTINCT file FROM (${ATTACHED})`).all();
    return new Set(rows.map((row) => FileRow.parse(row).file));
  }

  /** The threads with a run that hasn't settled, which a host that stopped left so. */
  unsettledThreads(): ThreadId[] {
    const sql = `SELECT DISTINCT thread_id AS id FROM runs WHERE status IN ${UNSETTLED}`;
    return this.#db.query(sql).all().map((row) => IdRow.parse(row).id);
  }

  /**
   * Keeps a streaming item's text so far, without a change number: clients have it from
   * the live appends, and get it whole when they open the thread (docs/chat.md 4.5.8).
   */
  keepText(item: Item): void {
    this.#db.query("UPDATE items SET data = ? WHERE id = ?").run(JSON.stringify(item), item.id);
  }

  /** Forgets the thread and every row of it. */
  delete(id: ThreadId): void {
    this.#db.query("DELETE FROM threads WHERE id = ?").run(id);
  }

  /**
   * The person's preferences as a client last set them, as they were written; `null` in a store
   * no client has set any in.
   */
  preferences(): unknown {
    const row = this.#db.query("SELECT data FROM config WHERE id = 1").get();
    return row === null ? null : JSON.parse(DataRow.parse(row).data);
  }

  /** Keeps the person's preferences, for a host that starts with no client to set them. */
  keepPreferences(preferences: unknown): void {
    const sql = `INSERT INTO config (id, data) VALUES (1, ?)
      ON CONFLICT (id) DO UPDATE SET data = excluded.data`;
    this.#db.query(sql).run(JSON.stringify(preferences));
  }

  /** The CLI chat `id`: its provider, and the conversation its CLI last said it's in. */
  cliChat(id: CliChatId): CliChatRow | undefined {
    const row = this.#db.query("SELECT provider, conversation FROM cli_chats WHERE id = ?").get(id);
    return row === null ? undefined : CliChatRow.parse(row);
  }

  /**
   * Keeps CLI chat `id` of `provider`, whose CLI starts in folder `cwd`, which is in no
   * conversation until its CLI says one.
   */
  addCliChat(id: CliChatId, provider: ProviderId, cwd: string): void {
    const sql = `INSERT INTO cli_chats (id, provider, cwd) VALUES (?, ?, ?)
      ON CONFLICT (id) DO UPDATE SET cwd = excluded.cwd`;
    this.#db.query(sql).run(id, provider, cwd);
  }

  /** The CLI chats whose CLIs last started in folder `cwd`. */
  cliChatsIn(cwd: string): CliChatInRow[] {
    const sql = "SELECT id, provider, conversation FROM cli_chats WHERE cwd = ? ORDER BY id";
    return this.#db.query(sql).all(cwd).map((row) => CliChatInRow.parse(row));
  }

  /** Writes CLI chat `chat` as another host had it, in folder `cwd`; refuses one it has. */
  takeCliChat(chat: CliChatInRow, cwd: string): void {
    const sql = "INSERT INTO cli_chats (id, provider, conversation, cwd) VALUES (?, ?, ?, ?)";
    this.#db.query(sql).run(chat.id, chat.provider, chat.conversation, cwd);
  }

  /** The folder each CLI chat's CLI last started in, by the chat, of those a folder is kept of. */
  cliChatFolders(): Map<CliChatId, string> {
    const rows = this.#db.query("SELECT id, cwd FROM cli_chats WHERE cwd IS NOT NULL").all();
    return new Map(rows.map((row) => CliChatFolderRow.parse(row)).map(({ id, cwd }) => [id, cwd]));
  }

  /** CLI chat `id` is in `conversation` now. */
  keepConversation(id: CliChatId, conversation: string): void {
    this.#db.query("UPDATE cli_chats SET conversation = ? WHERE id = ?").run(conversation, id);
  }

  forgetCliChat(id: CliChatId): void {
    this.#db.query("DELETE FROM cli_chats WHERE id = ?").run(id);
  }

  /** The moves' holds of worktrees' chats, by the checkout's folder. */
  moveHolds(): MoveHold[] {
    const rows = this.#db.query("SELECT cwd, move, held FROM move_holds ORDER BY cwd").all();
    return rows.map((row) => {
      const { cwd, move, held } = MoveHoldRow.parse(row);
      return { cwd, move, held: held === 1 };
    });
  }

  /** Keeps `hold`, in place of any other of its folder. */
  keepMoveHold(hold: MoveHold): void {
    const sql = `INSERT INTO move_holds (cwd, move, held) VALUES (?, ?, ?)
      ON CONFLICT (cwd) DO UPDATE SET move = excluded.move, held = excluded.held`;
    this.#db.query(sql).run(hold.cwd, hold.move, hold.held ? 1 : 0);
  }

  /** Forgets the hold of the chats of folder `cwd`. */
  dropMoveHold(cwd: string): void {
    this.#db.query("DELETE FROM move_holds WHERE cwd = ?").run(cwd);
  }

  /** The runs a page holds, newest first as queried, with their rows, all oldest first. */
  #page(newestFirst: Run[]): Rows {
    const runs = newestFirst.toReversed();
    const [oldest, newest] = [runs.at(0), runs.at(-1)];
    if (oldest === undefined || newest === undefined) {
      return { runs, items: [], requests: [] };
    }
    const span = [oldest.threadId, oldest.id, newest.id];
    const inPage = "AND run_id BETWEEN ? AND ?";
    return {
      runs,
      items: this.#query(Item, `${ITEMS} ${inPage} ORDER BY ordinal`, ...span),
      requests: this.#query(Request, `${REQUESTS} ${inPage} ORDER BY id`, ...span),
    };
  }

  #query<T>(schema: z.ZodType<T>, sql: string, ...bindings: (string | number)[]): T[] {
    return this.#db.query(sql).all(...bindings).map((row) => decode(schema, row));
  }

  #stored<T>(schema: z.ZodType<T>, sql: string, ...bindings: (string | number)[]): Stored<T>[] {
    return this.#db.query(sql).all(...bindings).map((row) => {
      const { data } = DataRow.parse(row);
      const json: unknown = JSON.parse(data);
      return { row: schema.parse(json), bytes: Buffer.byteLength(data) };
    });
  }
}

const RUNS = "SELECT data FROM runs WHERE thread_id = ?";
/** A removed run stays only to tell a client that held it, which catches up by what changed. */
const SHOWN_RUNS = `${RUNS} AND status != 'removed'`;
const UNSETTLED = "('queued', 'starting', 'running', 'stopping')";
/** Every file a message names: where its run started, or as an item when it joined one. */
const ATTACHED = `
  SELECT thread_id, json_extract(attached.value, '$.file') AS file
    FROM runs, json_each(runs.data, '$.prompt.attachments') AS attached
  UNION
  SELECT thread_id, json_extract(attached.value, '$.file') AS file
    FROM items, json_each(items.data, '$.payload.attachments') AS attached
    WHERE items.message_id IS NOT NULL`;
/** The settled runs that count as having run: a removed one doesn't. */
const ENDED = "('completed', 'interrupted', 'failed')";
/** The thread a thread is a subagent's of, as the index on it has it. */
const SUBAGENT_OF = "json_extract(data, '$.parent.threadId')";
const ITEMS = "SELECT data FROM items WHERE thread_id = ?";
const REQUESTS = "SELECT data FROM requests WHERE thread_id = ?";

function decode<T>(schema: z.ZodType<T>, row: unknown): T {
  const json: unknown = JSON.parse(DataRow.parse(row).data);
  return schema.parse(json);
}

function migrate(db: Database): void {
  const { user_version: done } = VersionRow.parse(db.query("PRAGMA user_version").get());
  if (done > MIGRATIONS.length) {
    throw new Error(
      `The chats were written by a newer build (schema ${String(done)}, this build knows `
      + `${String(MIGRATIONS.length)}).`,
    );
  }
  db.transaction(() => {
    for (const step of MIGRATIONS.slice(done)) {
      step(db);
    }
    db.run(`PRAGMA user_version = ${String(MIGRATIONS.length)}`);
  }).immediate();
}
