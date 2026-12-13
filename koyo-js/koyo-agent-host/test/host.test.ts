import { mkdirSync, readdirSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { afterEach, describe, expect, test } from "bun:test";

import { CliChats } from "../src/cli/chats";
import { Containers } from "../src/containers";
import { folder } from "../src/daemon/folder";
import { handlers } from "../src/host";
import { Moves } from "../src/move/moves";
import { HANDSHAKE_LIMIT, Windows } from "../src/pipes/window";
import { newId, RunId } from "../src/protocol/ids";
import type { Thread } from "../src/protocol/model";
import { FakeProvider } from "../src/providers/fake";
import { GeminiCliProvider } from "../src/providers/gemini/provider";
import { OpencodeProvider } from "../src/providers/opencode/provider";
import type { Provider } from "../src/providers/provider";
import { serve, type Server } from "../src/server/server";
import { Store } from "../src/store/store";
import { Uploads } from "../src/threads/attachments";
import { Threads } from "../src/threads/threads";
import { prompt } from "./support/actor";
import { running } from "./support/chat";
import { ignore } from "./support/handlers";
import { nowhere } from "./support/harness";
import { createdThread, LineClient, type Received } from "./support/line-client";
import { PLACES } from "./support/places";
import { CREATE } from "./support/records";
import { removeScratch, scratch } from "./support/scratch";
import { settle, until as eventually } from "./support/wait";

interface Running {
  readonly server: Server;
  readonly store: Store;
  readonly threads: Threads;
  readonly provider: FakeProvider;
  readonly dir: string;
  readonly socket: string;
  readonly attachments: string;
  readonly clients: LineClient[];
}

const hosts: Running[] = [];
afterEach(() => {
  for (const started of hosts.splice(0)) {
    for (const connected of started.clients) {
      connected.close();
    }
    started.server.stop();
    started.store.close();
  }
  removeScratch();
});

/** The `koyo` the hosts here are started with. */
const KOYO = "/Applications/Koyo.app/Contents/MacOS/koyo";

/** A host serving a scratch folder, `extraProviders` after its fake one, on a host if `onHost`. */
function host(extraProviders: readonly Provider[] = [], onHost = false): Running {
  const dir = scratch();
  const { socket, attachments, database } = folder(dir);
  mkdirSync(attachments);
  const store = Store.open(database);
  const provider = new FakeProvider();
  const providers = [provider, ...extraProviders];
  const { containers: sockets, terminals } = folder(dir);
  const windows = new Windows(HANDSHAKE_LIMIT);
  const containers = new Containers({
    folder: sockets, terminals, places: PLACES, store, windows, answers: () => answers,
  });
  const threads = new Threads({
    store,
    providers,
    attachments,
    koyo: KOYO,
    machine: folder(dir).machine,
    readings: folder(dir).readings,
    places: PLACES,
    door: (cwd) => {
      containers.open(cwd);
    },
    now: () => new Date().toISOString(),
  });
  const koyo = { program: KOYO, dataDir: folder(dir).data };
  const cli = new CliChats({ store, threads, files: folder(dir).cli, koyo });
  const answers = handlers({
    threads,
    cli,
    containers,
    windows,
    providers,
    attachments,
    uploads: Uploads.open(folder(dir).uploads, attachments),
    moves: new Moves({ store, threads, cli, providers, attachments, places: PLACES }),
    shutdown: ignore,
    onHost,
  });
  const server = serve(socket, answers);
  const started = { server, store, threads, provider, dir, socket, attachments, clients: [] };
  hosts.push(started);
  return started;
}

/** A client that said hello to `to`. */
async function client(to: Running): Promise<LineClient> {
  const connected = await LineClient.connect(to.socket);
  to.clients.push(connected);
  expect(await connected.hello()).toMatchObject({ line: { id: 0 } });
  return connected;
}

/** What the next line is: `result`, `error` or the event's name. */
function kind(received: Received): string {
  if (received.kind === "closed") {
    return "closed";
  }
  const { line } = received;
  if (typeof line !== "object" || line === null) {
    return "?";
  }
  if ("event" in line && typeof line.event === "string") {
    return line.event;
  }
  return "result" in line ? "result" : "error";
}

/** The next line of kind `wanted`, the ones before it skipped. */
async function until(from: LineClient, wanted: string): Promise<Received> {
  for (;;) {
    const received = await from.next();
    if (kind(received) === wanted || received.kind === "closed") {
      return received;
    }
  }
}

async function kinds(from: LineClient, count: number): Promise<string[]> {
  const seen: string[] = [];
  for (let index = 0; index < count; index += 1) {
    seen.push(kind(await from.next()));
  }
  return seen;
}

describe("the host", () => {
  test("hands the person's preferences to its providers, on what the machine runs, and answers "
    + "the catalog with them", async () => {
    const chats = host();
    const machine = { cli: { fake: { arguments: ["--verbose"] } } };
    writeFileSync(folder(chats.dir).machine, JSON.stringify(machine));
    const app = await client(chats);
    app.request(1, "machine.reload", {});
    expect(await app.next()).toMatchObject({ line: { id: 1, result: {} } });
    const catalog = { provider: "fake", cwd: chats.dir };
    chats.provider.settingsMode = "accept_edits";
    app.request(2, "catalog", catalog);
    expect(await app.next()).toMatchObject({ line: { result: { defaultMode: "accept_edits" } } });
    app.request(3, "preferences.set", { defaultMode: "auto", koyoTools: true, progress: true });
    expect(await app.next()).toMatchObject({ line: { id: 3, result: {} } });
    expect(chats.provider.config).toStrictEqual({
      antigravityProfile: null,
      defaultMode: "auto",
      koyoTools: KOYO,
      progress: true,
      instructions: true,
      cli: {
        fake: { model: null, effort: null, mode: null, arguments: ["--verbose"], environment: {} },
      },
    });
    app.request(4, "catalog", catalog);
    expect(await app.next()).toMatchObject({ line: { result: { defaultMode: "auto" } } });
  });

  test("opens a chat that names no mode in Koyo's default, with Koyo's tools and the progress tool",
    async () => {
      const chats = host();
      const app = await client(chats);
      const preferences = { defaultMode: "accept_edits", koyoTools: true, progress: true };
      app.request(1, "preferences.set", preferences);
      await app.next();
      const thread = chats.threads.create(CREATE);
      chats.threads.actor(thread.id).send(prompt("Find the flaky test."), "auto");
      expect(chats.provider.session.spec).toMatchObject({
        threadId: thread.id,
        permission: "accept_edits",
        koyoTools: { command: KOYO, args: ["mcp"] },
        progress: true,
        brief: null,
      });
    });

  test("keeps the brief a chat is created with, which its summary carries", async () => {
    const chats = host();
    const app = await client(chats);
    app.request(1, "threads.create", { ...CREATE, brief: "environment" });
    const made = createdThread(await app.next());
    expect(made.brief).toBe("environment");
    expect(chats.store.thread(made.id)?.brief).toBe("environment");
    app.request(2, "threads.watch", {});
    expect(await app.next()).toMatchObject({ line: { id: 2, result: [{ brief: "environment" }] } });
  });

  test("refuses a brief on a provider that can't tell its agent one, and makes no chat",
    async () => {
      const gemini = new GeminiCliProvider({ onHost: false, harness: nowhere, places: PLACES });
      const chats = host([gemini]);
      const app = await client(chats);
      app.request(1, "threads.create", { ...CREATE, provider: "gemini", brief: "environment" });
      const message = "`gemini` can't tell its agent what a chat was created to do, so it can't "
        + "take a chat with a brief.";
      const refused = { id: 1, error: { code: "provider_unavailable", message } };
      expect(await app.next()).toMatchObject({ line: refused });
      expect(chats.store.threads()).toStrictEqual([]);
    });

  test("leaves Koyo's tools and the progress tool off while the preferences don't name them",
    async () => {
      const chats = host();
      const app = await client(chats);
      app.request(1, "preferences.set", { defaultMode: null });
      await app.next();
      const thread = chats.threads.create(CREATE);
      chats.threads.actor(thread.id).send(prompt("Find the flaky test."), "auto");
      expect(chats.provider.session.spec).toMatchObject({ koyoTools: null, progress: false });
    });

  test("tells a thread's changes in step order, each before the answer that made it", async () => {
    const chats = host();
    const app = await client(chats);
    app.request(1, "threads.watch", {});
    expect(await app.next()).toMatchObject({ line: { id: 1, result: [] } });
    app.request(2, "threads.create", CREATE);
    expect(await kinds(app, 2)).toStrictEqual(["thread.summary", "result"]);
    const [thread] = chats.store.threads();
    if (thread === undefined) {
      throw new Error("The thread is stored.");
    }
    app.request(3, "threads.open", { threadId: thread.id, sinceSeq: null });
    expect(await app.next()).toMatchObject({ line: { id: 3, result: { runs: [] } } });
    app.request(4, "turns.send", {
      threadId: thread.id,
      prompt: prompt("Find the flaky test."),
      delivery: "auto",
    });
    expect(await kinds(app, 3)).toStrictEqual(["thread.changed", "thread.summary", "result"]);
    chats.provider.session.started();
    chats.provider.session.startsText("m1:0");
    chats.provider.session.report({ type: "item.appended", key: "m1:0", text: "Found it." });
    expect(await kinds(app, 3))
      .toStrictEqual(["thread.changed", "thread.changed", "item.appended"]);
  });

  test("refuses an attachment outside its folder", async () => {
    const chats = host();
    const app = await client(chats);
    const thread = chats.threads.create(CREATE);
    writeFileSync(join(chats.dir, "secret"), "");
    symlinkSync(join(chats.dir, "secret"), join(chats.attachments, "link.png"));
    const outside: [number, string][] = [[1, "../secret"], [2, "link.png"], [3, "missing.png"]];
    for (const [id, file] of outside) {
      app.request(id, "turns.send", {
        threadId: thread.id,
        prompt: { ...prompt("Look."), attachments: [{ file, name: file, mime: "image/png" }] },
        delivery: "auto",
      });
      expect(await app.next()).toMatchObject({ line: { id, error: { code: "bad_request" } } });
    }
  });

  test("refuses a message with neither words nor files", async () => {
    const chats = host();
    const app = await client(chats);
    const thread = chats.threads.create(CREATE);
    app.request(1, "turns.send", { threadId: thread.id, prompt: prompt(" \n"), delivery: "auto" });
    expect(await app.next()).toMatchObject({ line: { id: 1, error: { code: "bad_request" } } });
    const runId = newId(RunId);
    app.request(2, "queue.edit", { threadId: thread.id, runId, text: "", attachments: [] });
    expect(await app.next()).toMatchObject({ line: { id: 2, error: { code: "bad_request" } } });
  });

  test("forgets a client that went", async () => {
    const chats = host();
    const thread = chats.threads.create(CREATE);
    const gone = await client(chats);
    gone.request(1, "threads.open", { threadId: thread.id, sinceSeq: null });
    await gone.next();
    gone.close();
    await settle();
    const app = await client(chats);
    app.request(1, "turns.send", {
      threadId: thread.id,
      prompt: prompt("Find the flaky test."),
      delivery: "auto",
    });
    expect(await kinds(app, 1)).toStrictEqual(["result"]);
  });

  test("counts another client as busy: two builds don't take turns stopping it", async () => {
    const chats = host();
    await client(chats);
    const second = await LineClient.connect(chats.socket);
    chats.clients.push(second);
    expect(await second.hello()).toMatchObject({ line: { result: { busy: true } } });
    const third = await LineClient.connect(chats.socket);
    chats.clients.push(third);
    second.close();
    expect(await third.hello()).toMatchObject({ line: { result: { busy: true } } });
  });

  test("is told which chats have a tab, and lists it with them", async () => {
    const chats = host();
    const app = await client(chats);
    app.request(1, "threads.watch", {});
    await until(app, "result");
    app.request(2, "threads.create", { ...CREATE, cwd: chats.dir });
    const thread = createdThread(await until(app, "result"));
    expect(thread.tabOpen).toBe(true);
    app.request(3, "threads.tab", { threadId: thread.id, open: false });
    expect(await until(app, "thread.summary")).toMatchObject({
      line: { params: { id: thread.id, tabOpen: false } },
    });
    app.request(4, "threads.watch", {});
    expect(await until(app, "result")).toMatchObject({ line: { id: 3, result: {} } });
    expect(await until(app, "result")).toMatchObject({
      line: { id: 4, result: [{ id: thread.id, tabOpen: false }] },
    });
  });

  test("takes a tab's coming and going as no work, and what already holds as nothing", async () => {
    const chats = host();
    const app = await client(chats);
    app.request(1, "threads.create", { ...CREATE, cwd: chats.dir });
    const thread = createdThread(await until(app, "result"));
    const now = (): Thread => chats.threads.actor(thread.id).thread;
    app.request(2, "threads.tab", { threadId: thread.id, open: true });
    expect(await until(app, "result")).toMatchObject({ line: { id: 2, result: {} } });
    expect(now().seq).toBe(thread.seq);
    app.request(3, "threads.tab", { threadId: thread.id, open: false });
    expect(await until(app, "result")).toMatchObject({ line: { id: 3, result: {} } });
    expect(now()).toMatchObject({ tabOpen: false, updatedAt: thread.updatedAt });
    expect(now().seq).not.toBe(thread.seq);
  });

  test("answers a tab's closing at once, while the chat it stops takes its time", async () => {
    const chats = host();
    const app = await client(chats);
    const thread = chats.threads.create(CREATE);
    await running({ ...chats, thread });
    app.request(1, "threads.tab", { threadId: thread.id, open: false });
    expect(await until(app, "result")).toMatchObject({ line: { id: 1, result: {} } });
    expect(chats.store.latest(thread.id, 1).runs.at(0)?.status).toBe("stopping");
    const { session } = chats.provider;
    session.finished("interrupted");
    expect(await eventually(() => session.closed, 1_000)).toBe(true);
  });

  test("puts a chat that names no provider on its first", async () => {
    const chats = host();
    const app = await client(chats);
    app.request(1, "threads.create", { ...CREATE, cwd: chats.dir, provider: null });
    expect(createdThread(await until(app, "result")).provider).toBe("fake");
    app.request(2, "catalog", { provider: null, cwd: chats.dir });
    expect((await until(app, "result")).kind).toBe("line");
  });

  test("says a thread it doesn't have isn't there", async () => {
    const chats = host();
    const app = await client(chats);
    app.request(1, "threads.open", {
      threadId: "0193a2f0-6c1e-7b3a-9f21-4d5e6f708192",
      sinceSeq: null,
    });
    const refused = { line: { id: 1, error: { code: "thread_not_found" } } };
    expect(await app.next()).toMatchObject(refused);
  });

  test("routes status, catalog and threads across multiple providers", async () => {
    const agy = new FakeProvider({
      id: "antigravity",
      name: "Google Antigravity",
      capabilities: { plan: false, compact: false, rewind: false },
      clientMintsSessionId: false,
    });
    agy.settingsModel = "gemini-4-neon";
    const chats = host([agy]);
    const app = await client(chats);
    app.request(1, "providers.status", { refresh: false });
    expect(await app.next()).toMatchObject({
      line: {
        id: 1,
        result: [
          {
            provider: "fake",
            name: "Fake",
            chatView: { capabilities: { plan: true, rewind: true } },
          },
          {
            provider: "antigravity",
            name: "Google Antigravity",
            chatView: { capabilities: { plan: false, compact: false, rewind: false } },
          },
        ],
      },
    });
    app.request(2, "catalog", { provider: "antigravity", cwd: chats.dir });
    expect(await app.next()).toMatchObject({
      line: { id: 2, result: { defaultModel: "gemini-4-neon" } },
    });
    app.request(3, "threads.create", { ...CREATE, cwd: chats.dir, provider: "antigravity" });
    const thread = createdThread(await until(app, "result"));
    expect(thread.provider).toBe("antigravity");
    app.request(4, "turns.send", {
      threadId: thread.id,
      prompt: prompt("Hello Gemini."),
      delivery: "auto",
    });
    expect(await until(app, "result")).toMatchObject({ line: { id: 4, result: {} } });
    expect(agy.session.spec.sessionId).toBeNull();
    expect(chats.provider.sessions).toHaveLength(0);
  });
});

describe("a provider's status", () => {
  test("on a host offers no command to install or sign in, as Koyo puts each harness there",
    async () => {
      const opencode = new OpencodeProvider({
        environment: async () => await Promise.resolve({}),
        onHost: true,
        harness: nowhere,
      });
      const app = await client(host([opencode], true));
      app.request(1, "providers.status", { refresh: false });
      const offersNone = { installCommand: null, signInCommand: null };
      expect(await app.next()).toMatchObject({
        line: {
          id: 1,
          result: [
            { provider: "fake", ...offersNone },
            { provider: "opencode", state: "missing", ...offersNone },
          ],
        },
      });
    });
});

describe("attachments", () => {
  const UPLOAD = "0193a2f0-7a10-7b20-8c30-0d4e5f607182";
  const piece = Buffer.from("half a picture,").toString("base64");

  test("an unfinished one goes with its client", async () => {
    const chats = host();
    const app = await client(chats);
    const uploads = folder(chats.dir).uploads;
    app.request(1, "attachments.write", { uploadId: UPLOAD, data: piece, end: null });
    expect(await app.next()).toMatchObject({ line: { id: 1, result: { attachment: null } } });
    expect(readdirSync(uploads)).toStrictEqual([UPLOAD]);
    app.close();
    expect(await eventually(() => readdirSync(uploads).length === 0, 1_000)).toBe(true);
  });
});

describe("a move's hold", () => {
  test("of a worktree's chats is the move's: it outlasts its client, and ends with the move's "
    + "release", async () => {
    const chats = host();
    const thread = chats.threads.create(CREATE);
    const service = await client(chats);
    const hold = { cwd: CREATE.cwd, move: "01a2525e-7a10-7c3e-9d1f-6b2a3c4d5e6f" };
    service.request(1, "move.hold", hold);
    expect(await service.next()).toMatchObject({ line: { id: 1, result: { held: true } } });

    service.close();
    const again = await client(chats);
    again.request(1, "move.hold", hold);

    expect(await again.next()).toMatchObject({ line: { id: 1, result: { held: true } } });
    expect(() => chats.threads.actor(thread.id).send(prompt("Go on."), "auto")).toThrow("moving");
    again.request(2, "move.release", { move: hold.move });
    expect(await again.next()).toMatchObject({ line: { id: 2, result: {} } });
    expect(chats.threads.actor(thread.id).send(prompt("Go on."), "auto").delivered)
      .toBe("started");
  });
});
