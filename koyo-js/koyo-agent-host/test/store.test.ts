import { existsSync, mkdirSync, symlinkSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";

import { constants, Database } from "bun:sqlite";
import { afterEach, describe, expect, test } from "bun:test";

import { MessageId, newId } from "../src/protocol/ids";
import type { Attachment, Run } from "../src/protocol/model";
import { toolStarted } from "../src/providers/claude/tools";
import type { ToolBody } from "../src/providers/shared/bounds";
import { MIGRATIONS } from "../src/store/migrations";
import { Store } from "../src/store/store";
import { newItem, userMessage } from "../src/threads/records";
import { prompt } from "./support/actor";
import { placed, request, run, text, thread } from "./support/records";
import { removeScratch, scratch } from "./support/scratch";

/** Where the agents whose CLIs run Koyo's chats keep their files, as each finds it. */
const PLACES = ["CLAUDE_CONFIG_DIR", "XDG_DATA_HOME", "OPENCODE_DB", "HOME"] as const;
/** The store as the build before kept it: CLI chats, with no folder. */
const CLI_CHATS_WITHOUT_FOLDERS = 4;
/** The store as the build before kept it: items, with no time. */
const ITEMS_WITHOUT_TIMES = 7;

const open: Store[] = [];
const places = PLACES.map((name) => [name, process.env[name]] as const);
afterEach(() => {
  for (const opened of open.splice(0)) {
    opened.close();
  }
  for (const [name, value] of places) {
    if (value === undefined) {
      Reflect.deleteProperty(process.env, name);
    } else {
      process.env[name] = value;
    }
  }
  removeScratch();
});

function store(path = ":memory:"): Store {
  const opened = Store.open(path);
  open.push(opened);
  return opened;
}

test("lists a chat's pictures in its timeline's order, those of waiting messages last", () => {
  const chats = store();
  const chat = thread();
  const image = (file: string): Attachment => ({ file, name: file, mime: "image/png" });
  const sent = (attachments: Attachment[], status: Run["status"] = "completed"): Run => {
    const made = run(chat);
    return { ...made, status, prompt: { ...made.prompt, attachments } };
  };
  const gave = (...images: Attachment[]): ToolBody => {
    const read = toolStarted("Read", { file_path: "shots" });
    return { ...read, payload: { ...read.payload, images } };
  };
  const notes: Attachment = { file: "n.md", name: "n.md", mime: "application/octet-stream" };
  const first = sent([notes, image("1.png")]);
  const second = sent([image("4.png")]);
  const undone = sent([image("gone.png")], "removed");
  const waits = sent([image("5.png")], "queued");
  chats.commit(chat.id, {
    thread: chat,
    runs: [first, second, undone, waits],
    items: [
      newItem(second, placed(3), gave(), "completed"),
      userMessage(second, placed(2), second.prompt, "turn"),
      newItem(first, placed(1), gave(image("2.png"), image("3.png")), "completed"),
      userMessage(first, placed(0), first.prompt, "turn"),
      userMessage(undone, placed(4), undone.prompt, "turn"),
    ],
  });
  expect(chats.pictures(chat.id).map(({ file }) => file)).toStrictEqual([
    "1.png", "2.png", "3.png", "4.png", "5.png",
  ]);
});

describe("commit", () => {
  test("stamps every row it writes with the thread's next change number", () => {
    const chats = store();
    const chat = thread();
    const first = run(chat);
    const done = chats.commit(chat.id, { thread: chat, runs: [first] });
    expect(done.seq).toBe(1);
    expect(done.thread?.seq).toBe(1);
    expect(done.runs.map((row) => row.seq)).toStrictEqual([1]);
    const second = chats.commit(chat.id, {
      items: [text(first, 0, "Found it.")],
      requests: [request(first)],
    });
    expect(second.seq).toBe(2);
    expect(chats.head(chat.id)).toBe(2);
    expect(chats.thread(chat.id)?.seq).toBe(1);
    expect(chats.latest(chat.id, 10).items.map((row) => row.seq)).toStrictEqual([2]);
  });

  test("writes all of a step or none of it", () => {
    const chats = store();
    const stray = thread();
    expect(() => chats.commit(stray.id, { runs: [run(stray)] })).toThrow();
    expect(chats.head(stray.id)).toBe(0);
    expect(chats.latest(stray.id, 10).runs).toStrictEqual([]);
  });
});

describe("what was said last", () => {
  test("is the latest message or reply with text, whatever came after it", () => {
    const chats = store();
    const chat = thread();
    chats.commit(chat.id, { thread: chat });
    expect(chats.said(chat.id)).toBeNull();
    const turn = run(chat);
    const asked = prompt("Find the flaky test.");
    chats.commit(chat.id, { runs: [turn], items: [userMessage(turn, placed(0), asked, "turn")] });
    expect(chats.said(chat.id)).toStrictEqual({ ordinal: 0, text: "Find the flaky test." });
    chats.commit(chat.id, { items: [text(turn, 1)] });
    expect(chats.said(chat.id)?.ordinal).toBe(0);
    chats.commit(chat.id, { items: [text(turn, 2, "It shares a folder.")] });
    expect(chats.said(chat.id)).toStrictEqual({ ordinal: 2, text: "It shares a folder." });
  });
});

describe("reading a thread", () => {
  /** A thread of `count` runs, each with two items, the last with a request. */
  function filled(chats: Store, count: number): ReturnType<typeof thread> {
    const chat = thread();
    chats.commit(chat.id, { thread: chat });
    for (let index = 0; index < count; index += 1) {
      const turn = run(chat);
      chats.commit(chat.id, {
        runs: [turn],
        items: [text(turn, index * 2 + 1, "after"), text(turn, index * 2, "before")],
        requests: index === count - 1 ? [request(turn)] : [],
      });
    }
    return chat;
  }

  test("gives the latest runs, oldest first, with their rows in timeline order", () => {
    const chats = store();
    const chat = filled(chats, 5);
    const page = chats.latest(chat.id, 2);
    expect(page.runs).toHaveLength(2);
    expect(page.runs.map((row) => row.id)).toStrictEqual(page.runs.map((row) => row.id).toSorted());
    expect(page.items.map((row) => row.ordinal)).toStrictEqual([6, 7, 8, 9]);
    expect(page.requests).toHaveLength(1);
  });

  test("pages back through history by run", () => {
    const chats = store();
    const chat = filled(chats, 5);
    const latest = chats.latest(chat.id, 2);
    const oldestShown = latest.runs.at(0);
    if (oldestShown === undefined) {
      throw new Error("The thread has runs.");
    }
    const earlier = chats.before(chat.id, oldestShown.id, 2);
    expect(earlier.items.map((row) => row.ordinal)).toStrictEqual([2, 3, 4, 5]);
    expect(earlier.requests).toStrictEqual([]);
    const first = earlier.runs.at(0);
    if (first === undefined) {
      throw new Error("The page has runs.");
    }
    expect(chats.before(chat.id, first.id, 2).items.map((row) => row.ordinal))
      .toStrictEqual([0, 1]);
  });

  test("gives what changed after a change number", () => {
    const chats = store();
    const chat = filled(chats, 3);
    const head = chats.head(chat.id);
    const late = run(chat, "queued");
    chats.commit(chat.id, { runs: [late] });
    expect(chats.since(chat.id, head)).toStrictEqual({
      runs: [{ ...late, seq: head + 1 }],
      items: [],
      requests: [],
    });
  });

  test("keeps streaming text without a change number", () => {
    const chats = store();
    const chat = thread();
    const turn = run(chat, "running");
    const answer = text(turn, 0);
    chats.commit(chat.id, { thread: chat, runs: [turn], items: [answer] });
    const head = chats.head(chat.id);
    chats.keepText({ ...answer, seq: head, payload: { text: "The test shares a folder" } });
    expect(chats.head(chat.id)).toBe(head);
    expect(chats.since(chat.id, head).items).toStrictEqual([]);
    expect(chats.latest(chat.id, 1).items.at(0)?.payload).toStrictEqual({
      text: "The test shares a folder",
    });
  });

  test("forgets a deleted thread and all of its rows", () => {
    const chats = store();
    const chat = filled(chats, 2);
    chats.delete(chat.id);
    expect(chats.thread(chat.id)).toBeUndefined();
    expect(chats.latest(chat.id, 10)).toStrictEqual({ runs: [], items: [], requests: [] });
  });

  test("names the files its messages attach, one that joined a run's too, and tools gave", () => {
    const chats = store();
    const chat = thread();
    const started = run(chat);
    const a = { file: "a.png", name: "a.png", mime: "image/png" };
    const b = { file: "b.png", name: "b.png", mime: "image/png" };
    const first = { ...started, prompt: { ...started.prompt, attachments: [a] } };
    const joined = { ...started.prompt, attachments: [b] };
    const read = toolStarted("Read", { file_path: "c.png" });
    const c = { file: "c.png", name: "c.png", mime: "image/png" };
    const tool: ToolBody = { ...read, payload: { ...read.payload, images: [c] } };
    chats.commit(chat.id, {
      thread: chat,
      runs: [first],
      items: [
        userMessage(first, placed(1), joined, "steer"),
        newItem(first, placed(2), tool, "completed"),
      ],
    });
    expect(chats.attachments(chat.id).toSorted()).toStrictEqual(["a.png", "b.png", "c.png"]);
    expect(chats.pictures(chat.id)).toStrictEqual([b, c]);
    expect(chats.attachmentsIn(chat.cwd)).toStrictEqual(["a.png", "b.png", "c.png"]);
    expect(chats.allAttachments()).toStrictEqual(new Set(["a.png", "b.png", "c.png"]));
  });

  test("lists threads, the most recently changed first", () => {
    const chats = store();
    const older = { ...thread(), updatedAt: "2026-11-01T00:00:00.000Z" };
    const newer = { ...thread(), updatedAt: "2026-11-02T00:00:00.000Z" };
    chats.commit(older.id, { thread: older });
    chats.commit(newer.id, { thread: newer });
    expect(chats.threads().map((row) => row.id)).toStrictEqual([newer.id, older.id]);
  });
});

describe("open", () => {
  test("keeps what was written across a reopening", () => {
    const dir = scratch();
    const path = join(dir, "chats.sqlite");
    const chat = thread();
    const first = Store.open(path);
    first.commit(chat.id, { thread: chat });
    first.close();
    expect(store(path).thread(chat.id)).toStrictEqual({ ...chat, seq: 1 });
  });

  test("reads a chat kept before chats had a brief as having none", () => {
    const chats = store();
    const kept = thread();
    Reflect.deleteProperty(kept, "brief");
    chats.commit(kept.id, { thread: kept });
    expect(chats.thread(kept.id)?.brief).toBeNull();
  });

  test("refuses chats a newer build wrote", () => {
    const dir = scratch();
    const path = join(dir, "chats.sqlite");
    const newer = new Database(path, { create: true });
    newer.run(`PRAGMA user_version = ${String(MIGRATIONS.length + 1)}`);
    newer.close();
    expect(() => Store.open(path)).toThrow(/newer build/u);
  });

  test("says when what was kept before items had a time was said, as far as its run tells", () => {
    const path = join(scratch(), "chats.sqlite");
    const chat = thread();
    const asked = "2026-11-03T18:00:00.000Z";
    const ended = "2026-11-03T18:05:00.000Z";
    const ran = { ...run(chat), requestedAt: asked, endedAt: ended };
    const items = [
      userMessage(ran, placed(0), ran.prompt, "turn"),
      text(ran, 1, "Looking."),
      userMessage(ran, placed(2), { ...ran.prompt, messageId: newId(MessageId) }, "steer"),
      text(ran, 3, "Found it."),
    ];
    const old = new Database(path, { create: true, strict: true });
    for (const step of MIGRATIONS.slice(0, ITEMS_WITHOUT_TIMES)) {
      step(old);
    }
    old.query("INSERT INTO threads (id, cwd, head, updated_at, data) VALUES (?, ?, 1, ?, ?)")
      .run(chat.id, chat.cwd, chat.updatedAt, JSON.stringify(chat));
    old.query(`INSERT INTO runs (id, thread_id, status, message_id, seq, data)
      VALUES (?, ?, 'completed', ?, 1, ?)`)
      .run(ran.id, chat.id, ran.prompt.messageId, JSON.stringify(ran));
    for (const { at: _, ...item } of items) {
      const message = item.kind === "user_message" ? item.payload.messageId : null;
      old.query(`INSERT INTO items (id, thread_id, run_id, ordinal, message_id, seq, data)
        VALUES (?, ?, ?, ?, ?, 1, ?)`)
        .run(item.id, chat.id, ran.id, item.ordinal, message, JSON.stringify(item));
    }
    old.run(`PRAGMA user_version = ${String(ITEMS_WITHOUT_TIMES)}`);
    old.close();
    const kept = store(path).since(chat.id, 0).items;
    expect(kept.map(({ at }) => at)).toStrictEqual([asked, null, null, ended]);
  });

  test("says the folder each CLI chat kept before was started in, as its agent's files say", () => {
    const dir = scratch();
    const ledger = join(dir, "ledger");
    const linked = join(dir, "linked");
    mkdirSync(ledger);
    symlinkSync(ledger, linked);
    process.env["CLAUDE_CONFIG_DIR"] = join(dir, "claude");
    process.env["XDG_DATA_HOME"] = join(dir, "data");
    process.env["HOME"] = join(dir, "home");
    Reflect.deleteProperty(process.env, "OPENCODE_DB");
    lines(join(dir, "claude", "projects", "-ledger", "6d1f0c2a.jsonl"), [
      { type: "permission-mode", permissionMode: "default" },
      { type: "user", cwd: ledger },
      { type: "user", cwd: join(ledger, "src") },
    ]);
    const opencode = join(dir, "data", "opencode", "opencode.db");
    foreign(opencode, "session_v2 (id, directory)", [["ses_1", ledger]]);
    const uris = (...folders: string[]): string => JSON.stringify(
      folders.map((folder) => pathToFileURL(folder).href),
    );
    const agy = join(dir, "home", ".gemini", "antigravity-cli", "conversation_summaries.db");
    foreign(agy, "conversation_summaries (conversation_id, workspace_uris)", [
      ["agy-alone", uris(ledger)],
      ["agy-linked", uris(linked, ledger)],
      ["agy-added", uris(ledger, join(dir, "docs"))],
    ]);
    const path = join(dir, "chats.sqlite");
    const old = new Database(path, { create: true, strict: true });
    for (const step of MIGRATIONS.slice(0, CLI_CHATS_WITHOUT_FOLDERS)) {
      step(old);
    }
    const chats = [
      ["claude-kept", "claude", "6d1f0c2a"],
      ["claude-gone", "claude", "9e8d7c6b"],
      ["opencode", "opencode", "ses_1"],
      ["agy-alone", "antigravity", "agy-alone"],
      ["agy-linked", "antigravity", "agy-linked"],
      ["agy-added", "antigravity", "agy-added"],
    ];
    for (const chat of chats) {
      old.query("INSERT INTO cli_chats (id, provider, conversation) VALUES (?, ?, ?)").run(...chat);
    }
    old.run(`PRAGMA user_version = ${String(CLI_CHATS_WITHOUT_FOLDERS)}`);
    old.close();
    store(path);
    const kept = new Database(path, { strict: true });
    expect(kept.query("SELECT id, cwd FROM cli_chats ORDER BY id").all()).toStrictEqual([
      { id: "agy-added", cwd: null },
      { id: "agy-alone", cwd: ledger },
      { id: "agy-linked", cwd: linked },
      { id: "claude-gone", cwd: null },
      { id: "claude-kept", cwd: ledger },
      { id: "opencode", cwd: ledger },
    ]);
    kept.close();
    const logs = [opencode, agy].flatMap((db) => [`${db}-wal`, `${db}-shm`]);
    expect(logs.filter((log) => existsSync(log))).toStrictEqual([]);
  });
});

/** A file of JSON lines at `path`, one for each of `entries`. */
function lines(path: string, entries: readonly object[]): void {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, entries.map((entry) => `${JSON.stringify(entry)}\n`).join(""));
}

/**
 * Another program's database at `path` in WAL mode, with table `table` holding `rows`, as the
 * program leaves it once its last connection closes: with no log beside it.
 */
function foreign(path: string, table: string, rows: readonly (readonly string[])[]): void {
  mkdirSync(dirname(path), { recursive: true });
  const db = new Database(path, { create: true, strict: true });
  db.run("PRAGMA journal_mode = WAL");
  db.fileControl(constants.SQLITE_FCNTL_PERSIST_WAL, 0);
  db.run(`CREATE TABLE ${table}`);
  const name = table.slice(0, table.indexOf(" "));
  for (const row of rows) {
    db.query(`INSERT INTO ${name} VALUES (?, ?)`).run(...row);
  }
  db.close();
}
