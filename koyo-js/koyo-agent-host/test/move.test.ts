import { randomBytes } from "node:crypto";
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { afterEach, describe, expect, test } from "bun:test";

import { CliChats } from "../src/cli/chats";
import type { Holder } from "../src/move/holds";
import { Moves } from "../src/move/moves";
import { note } from "../src/move/note";
import { arrived } from "../src/move/takein";
import type { Arrival } from "../src/protocol/arrival";
import { CliChatId, ItemId, MessageId, newId, ThreadId } from "../src/protocol/ids";
import type { Prompt, Thread } from "../src/protocol/model";
import { Handed } from "../src/protocol/moves";
import { FakeProvider } from "../src/providers/fake";
import { Store } from "../src/store/store";
import { Threads } from "../src/threads/threads";
import { prompt } from "./support/actor";
import { ignore } from "./support/handlers";
import { PLACES } from "./support/places";
import { APPROVAL, CREATE, thread as record } from "./support/records";
import { removeScratch, scratch } from "./support/scratch";
import { settle } from "./support/wait";

const KOYO = "/Applications/Koyo.app/Contents/MacOS/koyo";
const A = "/Users/ana/code/ledger";
const B = "/home/ana/koyo/ledger/fix-login";
const ARRIVAL: Arrival = {
  from: { host: "Ana's MacBook Pro", system: "macOS", folder: A },
  to: { host: "buildbox", system: "Linux", folder: B },
  files: [".env"],
};
const MOVING = "This chat's worktree is moving";
const HELD = { event: "folder.held", params: { cwd: A, held: true } };
const MOVE = "01a2525e-7a10-7c3e-9d1f-6b2a3c4d5e6f";
const OTHER = "01a2525e-7b20-7a4c-8e2d-7c3b4d5e6f70";

interface Side {
  readonly store: Store;
  readonly provider: FakeProvider;
  readonly threads: Threads;
  readonly moves: Moves;
  readonly attachments: string;
}

const stores: Store[] = [];
afterEach(() => {
  for (const store of stores.splice(0)) {
    store.close();
  }
  removeScratch();
});

/** A host's chats, as its daemon keeps them, in a folder of the test's own. */
function side(): Side {
  const dir = scratch();
  const attachments = join(dir, "attachments");
  mkdirSync(attachments);
  const store = Store.open(join(dir, "host.db"));
  stores.push(store);
  return over(store, attachments);
}

/** The host `on` started again, over its store. */
function restarted(on: Side): Side {
  return over(on.store, on.attachments);
}

/** A host's chats over `store`, its messages' attachments in the folder `attachments`. */
function over(store: Store, attachments: string): Side {
  const dir = join(attachments, "..");
  const provider = new FakeProvider();
  const providers = [provider];
  const machine = join(dir, "machine.json");
  const now = (): string => new Date().toISOString();
  const threads = new Threads({
    store, providers, attachments, koyo: KOYO, machine, door: ignore, now, places: PLACES,
    readings: join(dir, "readings.json"),
  });
  const koyo = { program: KOYO, dataDir: dir };
  const cli = new CliChats({ store, threads, files: join(dir, "cli"), koyo });
  const moves = new Moves({ store, threads, cli, providers, attachments, places: PLACES });
  return { store, provider, threads, moves, attachments };
}

/** A workspace service, as the agent host sees a client: the lines it was sent, parsed. */
class Service implements Holder {
  readonly lines: unknown[] = [];

  readonly send = (line: string): void => {
    this.lines.push(JSON.parse(line));
  };

  /** The chats each `move.waiting` said the hold waits for. */
  waited(): unknown[] {
    return this.lines.flatMap((line) => {
      const waiting = typeof line === "object" && line !== null && "event" in line
        && line.event === "move.waiting" && "params" in line;
      return waiting ? [line.params] : [];
    });
  }
}

/** Where an opened thread's lines go: kept, parsed. */
function subscriber(): { readonly lines: unknown[]; readonly send: (line: string) => void } {
  const lines: unknown[] = [];
  return { lines, send: (line) => lines.push(JSON.parse(line)) };
}

/** Every piece of the chats of `A` that `from` hands over, each as the wire carries it. */
async function handedOver(from: Side, by: Holder): Promise<Handed[]> {
  const pieces: Handed[] = [];
  const next = async (): Promise<Handed | null> => await from.moves.handOver(A, MOVE, by);
  for (let piece = await next(); piece !== null; piece = await next()) {
    pieces.push(Handed.parse(JSON.parse(JSON.stringify(piece))));
  }
  return pieces;
}

/** Moves the chats of `A` from `from` to `B` on `to`: held, handed over, taken in, forgotten. */
async function move(from: Side, to: Side): Promise<void> {
  const service = new Service();
  expect(await from.threads.holds.hold(A, MOVE, service)).toBe(true);
  for (const piece of await handedOver(from, service)) {
    await to.moves.takeIn(ARRIVAL, piece);
  }
  await from.moves.forget(A);
  expect([heldFolders(from), heldFolders(restarted(from))]).toStrictEqual([[], []]);
}

/** What `on` tells a client that watches threads of the folders whose chats it holds, parsed. */
function heldFolders(on: Side): unknown[] {
  return on.threads.holds.lines().map((line): unknown => JSON.parse(line));
}

/** A chat that worked, and the picture its message attached. */
interface Worked {
  readonly thread: Thread;
  readonly file: string;
}

/** A chat in `cwd` with a turn of a message with a picture attached, and a plan left pending. */
async function worked(on: Side, cwd = A): Promise<Worked> {
  const thread = on.threads.create({ ...CREATE, cwd });
  const file = `${crypto.randomUUID()}.png`;
  writeFileSync(join(on.attachments, file), randomBytes(5 * 1024 * 1024));
  const sent: Prompt = {
    messageId: newId(MessageId),
    text: "What's in the picture?",
    attachments: [{ file, name: "shot.png", mime: "image/png" }],
  };
  on.threads.actor(thread.id).send(sent, "auto");
  on.provider.session.started();
  on.provider.session.startsText("m1:0");
  on.provider.session.report({ type: "request", request: { kind: "plan", markdown: "# Plan" } });
  on.provider.session.finished();
  await settle();
  return { thread: stored(on, thread.id), file };
}

function stored(on: Side, id: ThreadId): Thread {
  const thread = on.store.thread(id);
  if (thread === undefined) {
    throw new Error("The thread isn't stored.");
  }
  return thread;
}

/** What a host keeps of its chats, files and all: the same before a take-in and after its undo. */
function kept(on: Side): unknown {
  const threads = on.store.threads().map((thread) => ({
    thread,
    rows: on.store.latest(thread.id, 100),
  }));
  return { threads, attachments: readdirSync(on.attachments).toSorted() };
}

describe("a move of a worktree's chats", () => {
  test("keeps each chat's id, runs, items, requests and attachments, in the new folder, which "
    + "remembers the one it left", async () => {
    const [from, to] = [side(), side()];
    const { thread, file } = await worked(from);
    const rows = from.store.latest(thread.id, 100);
    const head = from.store.head(thread.id);
    const picture = readFileSync(join(from.attachments, file));
    expect(rows.items.length).toBeGreaterThan(1);
    expect(rows.requests).toHaveLength(1);

    await move(from, to);

    const moved = { ...thread, cwd: B, folders: [A], arrival: ARRIVAL };
    expect(stored(to, thread.id)).toStrictEqual(moved);
    expect(to.store.latest(thread.id, 100)).toStrictEqual(rows);
    expect(to.store.head(thread.id)).toBe(head);
    expect(readFileSync(join(to.attachments, file))).toStrictEqual(picture);
    const opened = to.threads.actor(thread.id).open(subscriber(), null);
    expect(opened).toMatchObject({ thread: { folders: [A] } });
  });

  test("tells the agent of the move with the first turn after it, which the timeline doesn't "
    + "show as the person's words, and not again", async () => {
    const [from, to] = [side(), side()];
    const { thread } = await worked(from);
    await move(from, to);
    const actor = to.threads.actor(thread.id);

    actor.send(prompt("Run the tests again."), "auto");
    to.provider.session.started();
    to.provider.session.finished();
    await settle();
    actor.send(prompt("And the linter."), "auto");

    expect(to.provider.session.turns.map((turn) => turn.text)).toStrictEqual([
      `${note(ARRIVAL)}\n\nRun the tests again.`,
      "And the linter.",
    ]);
    const said = to.store.latest(thread.id, 100).items.flatMap((item) => {
      return item.kind === "user_message" ? [item.payload.text] : [];
    });
    const words = ["What's in the picture?", "Run the tests again.", "And the linter."];
    expect(said).toStrictEqual(words);
    expect(stored(to, thread.id).arrival).toBeNull();
  });

  test("leaves nothing of the worktree's chats on the host it left, and the others as they were",
    async () => {
      const [from, to] = [side(), side()];
      const moving = await worked(from);
      const staying = await worked(from, "/Users/ana/code/other");
      const chat = newId(CliChatId);
      from.store.addCliChat(chat, "fake", A);
      from.store.keepConversation(chat, "c0ffee");

      await move(from, to);

      expect(from.store.threads().map((thread) => thread.id)).toStrictEqual([staying.thread.id]);
      expect(from.store.latest(moving.thread.id, 100).runs).toStrictEqual([]);
      expect(readdirSync(from.attachments)).toStrictEqual([staying.file]);
      expect(from.store.cliChat(chat)).toBeUndefined();
      expect(to.store.cliChat(chat)).toStrictEqual({ provider: "fake", conversation: "c0ffee" });
      expect(to.store.cliChatsIn(B).map((each) => each.id)).toStrictEqual([chat]);
    });

  test("refuses a chat the taking host has already", async () => {
    const [from, to] = [side(), side()];
    await worked(from);
    const service = new Service();
    await from.threads.holds.hold(A, MOVE, service);
    const pieces = await handedOver(from, service);
    for (const piece of pieces) {
      await to.moves.takeIn(ARRIVAL, piece);
    }
    const [first] = pieces;
    if (first === undefined) {
      throw new Error("Nothing was handed over.");
    }
    expect(to.moves.takeIn(ARRIVAL, first)).rejects.toThrow("This host has chat");
  });

  test("undone, leaves the taking host as it was", async () => {
    const [from, to] = [side(), side()];
    await worked(from);
    await worked(from);
    await worked(to, B.replace("fix-login", "main"));
    const before = kept(to);
    const service = new Service();
    await from.threads.holds.hold(A, MOVE, service);
    const pieces = await handedOver(from, service);

    for (const piece of pieces.slice(0, -1)) {
      await to.moves.takeIn(ARRIVAL, piece);
    }
    expect(kept(to)).not.toStrictEqual(before);
    await to.moves.forget(B);

    expect(kept(to)).toStrictEqual(before);
    expect(from.store.threadsIn(A)).toHaveLength(2);
  });
});

describe("a chat that arrives", () => {
  const C = "/Users/ana/koyo/ledger/fix-login";
  const back: Arrival = {
    from: ARRIVAL.to,
    to: { host: "Mac mini", system: "macOS", folder: C },
    files: [".env.local"],
  };

  test("again before a turn tells its agent of the move from where it was last told, and "
    + "remembers every folder it had", () => {
    const once = arrived({ ...record(), cwd: A }, ARRIVAL);
    const twice = arrived(once, back);

    expect(twice).toMatchObject({ cwd: C, folders: [A, B] });
    expect(twice.arrival).toStrictEqual({
      from: ARRIVAL.from,
      to: back.to,
      files: [".env", ".env.local"],
    });
  });

  test("back where its agent was last told tells it nothing, and a subagent's is told nothing",
    () => {
      const home: Arrival = { from: ARRIVAL.to, to: ARRIVAL.from, files: [] };
      const returned = arrived(arrived({ ...record(), cwd: A }, ARRIVAL), home);
      const parent = { threadId: newId(ThreadId), itemId: newId(ItemId) };

      expect(returned).toMatchObject({ cwd: A, folders: [B], arrival: null });
      expect(arrived({ ...record(), cwd: A, parent }, ARRIVAL).arrival).toBeNull();
    });
});

describe("a hold of a worktree's chats", () => {
  test("starts no turn and makes no chat there, and says so, until it's released", async () => {
    const on = side();
    const { thread } = await worked(on);
    const elsewhere = on.threads.create({ ...CREATE, cwd: B });
    const actor = on.threads.actor(thread.id);
    const watching = subscriber();
    on.threads.watch(watching);
    const service = new Service();

    expect(await on.threads.holds.hold(A, MOVE, service)).toBe(true);

    expect(watching.lines).toStrictEqual([HELD]);
    const later = subscriber();
    on.threads.watch(later);
    expect(later.lines).toStrictEqual([HELD]);
    expect(() => actor.send(prompt("Go on."), "auto")).toThrow(MOVING);
    expect(() => on.threads.create({ ...CREATE, cwd: A })).toThrow(MOVING);
    const [ran] = on.store.latest(thread.id, 1).runs;
    if (ran === undefined) {
      throw new Error("The chat has no run.");
    }
    expect(on.threads.rewind(thread.id, ran.id, false)).rejects.toThrow(MOVING);
    const [plan] = on.store.state(thread.id).pending;
    if (plan === undefined) {
      throw new Error("The plan isn't pending.");
    }
    expect(() => {
      actor.respond(plan.id, { kind: "plan", decision: "implement" });
    }).toThrow(MOVING);
    expect(on.store.state(thread.id).pending).toStrictEqual([plan]);
    expect(on.threads.actor(elsewhere.id).send(prompt("Elsewhere."), "auto").delivered)
      .toBe("started");

    on.moves.release(MOVE);

    expect(watching.lines).toContainEqual({ ...HELD, params: { cwd: A, held: false } });
    expect(actor.send(prompt("Go on."), "auto").delivered).toBe("started");
  });

  test("leaves a held queue held, and starts none of it", async () => {
    const on = side();
    const thread = on.threads.create({ ...CREATE, cwd: A });
    const actor = on.threads.actor(thread.id);
    actor.send(prompt("Find the flaky test."), "auto");
    on.provider.session.started();
    const { runId } = actor.send(prompt("Then fix it."), "queue");
    actor.stop(true);
    await settle();
    const service = new Service();

    expect(await on.threads.holds.hold(A, MOVE, service)).toBe(true);

    expect(() => actor.sendNow(runId)).toThrow(MOVING);
    expect(() => {
      actor.resume();
    }).toThrow(MOVING);
    expect(on.store.state(thread.id).unsettled.map((run) => run.status)).toStrictEqual(["queued"]);
    on.moves.release(MOVE);
    expect(actor.sendNow(runId)).toBe("started");
  });

  test("waits for the chats at work or waiting on their person, saying which, and answers once "
    + "none is", async () => {
    const on = side();
    const working = on.threads.create({ ...CREATE, cwd: A });
    const asking = on.threads.create({ ...CREATE, cwd: A });
    on.threads.actor(working.id).send(prompt("Find the flaky test."), "auto");
    const sessions = on.provider.sessions;
    on.threads.actor(asking.id).send(prompt("Run the suite."), "auto");
    sessions[1]?.started();
    const asked = sessions[1]?.ask(APPROVAL, true);
    await settle();
    sessions[1]?.finished();
    await settle();
    expect(on.store.state(asking.id).unsettled).toStrictEqual([]);
    const idle = on.threads.create({ ...CREATE, cwd: A });
    const chats = new Map(on.threads.chatsIn(A).map((chat) => [chat.threadId, chat.atWork]));
    expect(chats).toStrictEqual(new Map([[working.id, true], [asking.id, true], [idle.id, false]]));
    const service = new Service();
    let answered: boolean | undefined;

    const hold = on.threads.holds.hold(A, MOVE, service).then((held) => {
      answered = held;
    });
    await settle();
    expect(answered).toBeUndefined();
    expect(service.waited()).toStrictEqual([
      { cwd: A, threads: [working.id, asking.id].toSorted() },
    ]);
    expect(on.threads.actor(working.id).send(prompt("Also the linter."), "auto").delivered)
      .not.toBe("started");

    sessions[0]?.started();
    sessions[0]?.finished();
    await settle();
    sessions[0]?.started();
    sessions[0]?.finished();
    await settle();
    expect(answered).toBeUndefined();
    expect(service.waited().at(-1)).toStrictEqual({ cwd: A, threads: [asking.id] });

    const [request] = on.store.state(asking.id).pending;
    if (request === undefined || asked === undefined) {
      throw new Error("The approval isn't pending.");
    }
    on.threads.actor(asking.id).respond(request.id, {
      kind: "approval",
      decision: "allow",
      message: null,
    });
    await hold;

    expect(answered).toBe(true);
    expect(await asked.answer).toMatchObject({ decision: "allow" });
  });

  test("that waits is cancelled by a release, and one taken ends with it", async () => {
    const on = side();
    const thread = on.threads.create({ ...CREATE, cwd: A });
    const actor = on.threads.actor(thread.id);
    actor.send(prompt("Find the flaky test."), "auto");
    on.provider.session.started();
    const service = new Service();

    const waiting = on.threads.holds.hold(A, MOVE, service);
    await settle();
    on.moves.release(MOVE);

    expect(await waiting).toBe(false);
    on.provider.session.finished();
    await settle();
    expect(actor.send(prompt("Go on."), "auto").delivered).toBe("started");
    on.provider.session.started();
    on.provider.session.finished();
    await settle();
    expect(await on.threads.holds.hold(A, MOVE, service)).toBe(true);
    on.moves.release(MOVE);
    expect(actor.send(prompt("Go on."), "auto").delivered).toBe("started");
  });

  test("is its move's: it outlasts the client that asked and the host, and no other move has it "
    + "or the chats handed over", async () => {
    const on = side();
    const { thread } = await worked(on);
    const [service, again] = [new Service(), new Service()];
    expect(await on.threads.holds.hold(A, MOVE, service)).toBe(true);

    on.moves.drop(service);
    expect(() => on.threads.actor(thread.id).send(prompt("Go on."), "auto")).toThrow(MOVING);
    expect(await on.threads.holds.hold(A, MOVE, again)).toBe(true);
    expect(on.moves.handOver(A, OTHER, again)).rejects.toThrow("doesn't hold");
    expect(on.threads.holds.hold(A, OTHER, again)).rejects.toThrow("Another move holds");
    on.moves.release(OTHER);
    const after = restarted(on);
    expect(heldFolders(after)).toStrictEqual([HELD]);
    expect(() => after.threads.actor(thread.id).send(prompt("Go on."), "auto")).toThrow(MOVING);

    after.moves.release(MOVE);

    expect(after.threads.actor(thread.id).send(prompt("Go on."), "auto").delivered)
      .toBe("started");
    expect(heldFolders(restarted(after))).toStrictEqual([]);
  });

  test("asked again for its move by another client waits for the same hold, and tells it what it "
    + "waits for", async () => {
    const on = side();
    const thread = on.threads.create({ ...CREATE, cwd: A });
    on.threads.actor(thread.id).send(prompt("Find the flaky test."), "auto");
    on.provider.session.started();
    const [gone, service] = [new Service(), new Service()];
    const unanswered = on.threads.holds.hold(A, MOVE, gone);
    await settle();
    on.moves.drop(gone);

    const held = on.threads.holds.hold(A, MOVE, service);
    await settle();
    expect(service.waited()).toStrictEqual([{ cwd: A, threads: [thread.id] }]);
    on.provider.session.finished();

    expect(await held).toBe(true);
    expect(Bun.peek.status(unanswered)).toBe("pending");
  });
});
