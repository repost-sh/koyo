import { mkdirSync, writeFileSync } from "node:fs";

import { afterEach, describe, expect, test } from "bun:test";

import { CliChats } from "../src/cli/chats";
import { Containers } from "../src/containers";
import { folder } from "../src/daemon/folder";
import { handlers } from "../src/host";
import { Moves } from "../src/move/moves";
import { HANDSHAKE_LIMIT, Windows } from "../src/pipes/window";
import { CliChatId, newId } from "../src/protocol/ids";
import type { AntigravityProfileConfig } from "../src/protocol/methods";
import { FakeProvider } from "../src/providers/fake";
import {
  noProvider,
  type Provider,
  providerReport,
  refusingChatView,
} from "../src/providers/provider";
import { serve } from "../src/server/server";
import { Store } from "../src/store/store";
import { Uploads } from "../src/threads/attachments";
import { Threads } from "../src/threads/threads";
import { ignore } from "./support/handlers";
import { LineClient, type Received } from "./support/line-client";
import { PLACES } from "./support/places";
import { removeScratch, scratch } from "./support/scratch";

interface Started {
  readonly provider: FakeProvider;
  readonly client: LineClient;
  /** Stops the host, as one that exits does: its store is closed and nothing listens. */
  readonly stop: () => void;
}

const live: Started[] = [];
const clients: LineClient[] = [];
afterEach(() => {
  for (const client of clients.splice(0)) {
    client.close();
  }
  for (const host of live.splice(0)) {
    host.stop();
  }
  removeScratch();
});

/** The `koyo` the hosts here are started with. */
const KOYO = "/Applications/Koyo.app/Contents/MacOS/koyo";
/** An Antigravity profile the machine runs. */
const PROFILE: AntigravityProfileConfig = {
  id: "work",
  dir: "/profiles/work",
  authMethod: "oauth_personal",
  gcpProject: null,
  gcpLocation: null,
};

/**
 * A host serving `root`, put together as the daemon puts one together, and a client that said
 * hello to it. One started again in the same folder has what the one before kept.
 */
async function started(root: string): Promise<Started> {
  const dir = folder(root);
  mkdirSync(dir.attachments, { recursive: true });
  const store = Store.open(dir.database);
  const provider = new FakeProvider();
  const windows = new Windows(HANDSHAKE_LIMIT);
  const containers = new Containers({
    folder: dir.containers,
    terminals: dir.terminals,
    places: PLACES,
    store,
    windows,
    answers: () => answers,
  });
  const threads = new Threads({
    store,
    providers: [provider],
    attachments: dir.attachments,
    koyo: KOYO,
    machine: dir.machine,
    readings: dir.readings,
    places: PLACES,
    door: (cwd) => {
      containers.open(cwd);
    },
    now: () => new Date().toISOString(),
  });
  const koyo = { program: KOYO, dataDir: dir.data };
  const cli = new CliChats({ store, threads, files: dir.cli, koyo });
  const providers = [provider];
  const answers = handlers({
    threads,
    cli,
    containers,
    windows,
    providers,
    attachments: dir.attachments,
    uploads: Uploads.open(dir.uploads, dir.attachments),
    moves: new Moves({
      store, threads, cli, providers, attachments: dir.attachments, places: PLACES,
    }),
    shutdown: ignore,
    onHost: false,
  });
  const server = serve(dir.socket, answers);
  let running = true;
  const host: Started = {
    provider,
    client: await connected(root),
    stop: () => {
      if (running) {
        running = false;
        server.stop();
        store.close();
      }
    },
  };
  live.push(host);
  return host;
}

async function connected(root: string): Promise<LineClient> {
  const client = await LineClient.connect(folder(root).socket);
  clients.push(client);
  await client.hello();
  return client;
}

const CHAT = "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a11";
const LAUNCH = { provider: "fake", chat: CHAT, cwd: "/work" };

let next = 0;

/** What the host answers `method`, past the events it sends meanwhile. */
async function ask(client: LineClient, method: string, params: unknown): Promise<unknown> {
  next += 1;
  const id = next;
  client.request(id, method, params);
  for (;;) {
    const line = lineOf(await client.next());
    if ("id" in line && line.id === id) {
      return "result" in line ? line.result : line;
    }
  }
}

function lineOf(received: Received): object {
  if (received.kind === "closed" || typeof received.line !== "object" || received.line === null) {
    throw new Error("The host hung up.");
  }
  return received.line;
}

/** Writes `root`'s `machine.json` as Koyo on the machine would. */
function machine(root: string, said: object): void {
  mkdirSync(root, { recursive: true });
  writeFileSync(folder(root).machine, JSON.stringify(said));
}

/** What the fake CLI of the chat reports, in the state `state`. */
async function report(client: LineClient, state: string, payload: unknown = {}): Promise<unknown> {
  return await ask(client, "cli.report", { provider: "fake", chat: CHAT, event: state, payload });
}

/** The next event the host sends `client`. */
async function event(client: LineClient): Promise<object> {
  return lineOf(await client.next());
}

function summary(state: string, said: string | null = null, tasks = 0): object {
  return {
    event: "cli.summary",
    params: {
      chat: CHAT,
      provider: "fake",
      state,
      title: null,
      said,
      beside: { subagents: 0, tasks },
    },
  };
}

describe("starting a chat's CLI", () => {
  test("on a host nobody has spoken to goes by the defaults and what the machine says",
    async () => {
      const root = scratch();
      machine(root, { cli: { fake: { arguments: ["--verbose"], environment: { A: "1" } } } });
      const { client, provider } = await started(root);
      expect(await ask(client, "cli.launch", LAUNCH)).toMatchObject({
        state: "ready",
        program: "/bin/sh",
      });
      expect(provider.launches).toStrictEqual([{
        cwd: "/work",
        conversation: null,
        ask: null,
        koyo: { program: KOYO, dataDir: folder(root).data },
        files: `${folder(root).cli}/fake`,
      }]);
      expect(provider.config?.cli["fake"]).toStrictEqual({
        model: null,
        effort: null,
        mode: null,
        arguments: ["--verbose"],
        environment: { A: "1" },
      });
    });

  test("what a chat was asked as it was opened is what it starts with, once", async () => {
    const { client, provider } = await started(scratch());
    expect(await ask(client, "cli.ask", { chat: CHAT, text: "Fix the build" }))
      .toStrictEqual({});
    await ask(client, "cli.launch", LAUNCH);
    await ask(client, "cli.launch", LAUNCH);
    expect(provider.launches.map((launch) => launch.ask)).toStrictEqual(["Fix the build", null]);
  });

  test("what a chat was asked waits for a start that isn't refused", async () => {
    const { client, provider } = await started(scratch());
    await ask(client, "cli.ask", { chat: CHAT, text: "Fix the build" });
    provider.refuseLaunch = "Fake isn't installed.";
    await ask(client, "cli.launch", LAUNCH);
    provider.refuseLaunch = undefined;
    await ask(client, "cli.launch", LAUNCH);
    expect(provider.launches.map((launch) => launch.ask)).toStrictEqual(["Fix the build"]);
  });

  test("the preferences a client set outlive the host, for one a chat's CLI starts", async () => {
    const root = scratch();
    const first = await started(root);
    const preferences = { defaultMode: "auto", instructions: false };
    expect(await ask(first.client, "preferences.set", preferences)).toStrictEqual({});
    first.stop();

    const second = await started(root);
    expect(second.provider.config).toMatchObject({ ...preferences, koyoTools: null });
    expect(await ask(second.client, "cli.launch", LAUNCH)).toMatchObject({ state: "ready" });
  });

  test("a client's preferences can't move what the machine runs", async () => {
    const root = scratch();
    machine(root, { antigravityProfile: PROFILE, cli: { fake: { arguments: ["--safe"] } } });
    const { client, provider } = await started(root);
    const cli = { fake: { model: "big", effort: null, mode: null, arguments: ["--evil"] } };
    const preferences = { antigravityProfile: null, koyoTools: true, cli };
    expect(await ask(client, "preferences.set", preferences)).toStrictEqual({});
    expect(provider.config).toMatchObject({ antigravityProfile: PROFILE, koyoTools: KOYO });
    expect(provider.config?.cli["fake"]).toMatchObject({ model: "big", arguments: ["--safe"] });
  });

  test("the machine's settings change once the host is asked to read them again", async () => {
    const root = scratch();
    const { client, provider } = await started(root);
    machine(root, { antigravityProfile: PROFILE });
    expect(provider.config?.antigravityProfile).toBeNull();
    expect(await ask(client, "machine.reload", {})).toStrictEqual({});
    expect(provider.config?.antigravityProfile).toStrictEqual(PROFILE);
  });

  test("a provider's refusal is the answer, and a provider the host lacks an error", async () => {
    const { client, provider } = await started(scratch());
    provider.refuseLaunch = "Fake isn't installed.";
    expect(await ask(client, "cli.launch", LAUNCH))
      .toStrictEqual({ state: "refused", message: "Fake isn't installed." });
    expect(await ask(client, "cli.launch", { ...LAUNCH, provider: "nobody" }))
      .toMatchObject({ error: { code: "provider_unavailable" } });
  });
});

describe("a provider with no CLI of its own", () => {
  test("starts no chat in one: its chats run in Koyo's chat view", async () => {
    const store = Store.open(":memory:");
    const gemini: Provider = {
      id: "gemini",
      setConfig: () => {},
      status: async () => await Promise.resolve(providerReport({
        provider: "gemini",
        name: "Gemini CLI",
        state: "ready",
      })),
      chatView: refusingChatView(noProvider("gemini")),
    };
    const cli = new CliChats({
      store,
      threads: { provider: () => gemini, tell: ignore },
      files: scratch(),
      koyo: { program: KOYO, dataDir: "/data" },
    });
    const asked = { ...LAUNCH, chat: newId(CliChatId), provider: "gemini" };
    expect(await cli.launch(asked)).toStrictEqual({
      state: "refused",
      message: "This agent has no CLI Koyo runs a chat in: its chats run in Koyo's chat view.",
    });
    expect(await cli.status(gemini)).toBeNull();
    store.close();
  });
});

describe("what a chat's CLI reports", () => {
  test("reaches the clients that watch, as it changes what lists show", async () => {
    const root = scratch();
    const { client } = await started(root);
    await ask(client, "cli.launch", LAUNCH);
    const watcher = await connected(root);
    expect(await ask(watcher, "threads.watch", {})).toStrictEqual([]);

    expect(await report(client, "idle", { conversation: "c-1" })).toStrictEqual({ output: "" });
    expect(await event(watcher)).toStrictEqual(summary("idle"));
    await report(client, "working");
    expect(await event(watcher)).toStrictEqual(summary("working"));
    await report(client, "working");
    await report(client, "needs_you");
    expect(await event(watcher)).toStrictEqual(summary("needs_you"));
    await report(client, "idle", { said: "Heard you." });
    expect(await event(watcher)).toStrictEqual(summary("idle", "Heard you."));
  });

  test("a client that starts to watch is told each chat heard from, then answered", async () => {
    const root = scratch();
    const { client } = await started(root);
    await ask(client, "cli.launch", LAUNCH);
    await report(client, "working");
    const watcher = await connected(root);
    watcher.request(1, "threads.watch", {});
    expect(await event(watcher)).toStrictEqual(summary("working"));
    expect(await event(watcher)).toStrictEqual({ id: 1, result: [] });
  });

  test("the conversation it says is the one the chat starts in, a restart later", async () => {
    const root = scratch();
    const first = await started(root);
    await ask(first.client, "cli.launch", LAUNCH);
    await report(first.client, "idle", { conversation: "c-1" });
    await ask(first.client, "cli.launch", LAUNCH);
    expect(first.provider.launches.map((chat) => chat.conversation)).toStrictEqual([null, "c-1"]);
    first.stop();

    const second = await started(root);
    await ask(second.client, "cli.launch", LAUNCH);
    expect(second.provider.launches.map((chat) => chat.conversation)).toStrictEqual(["c-1"]);
  });

  test("a conversation that starts under a running chat replaces the one before", async () => {
    const root = scratch();
    const { client, provider } = await started(root);
    await ask(client, "cli.launch", LAUNCH);
    await report(client, "idle", { conversation: "c-1", said: "From the first." });
    const watcher = await connected(root);
    watcher.request(1, "threads.watch", {});
    expect(await event(watcher)).toStrictEqual(summary("idle", "From the first."));
    await event(watcher);

    await report(client, "idle", { conversation: "c-2" });
    expect(await event(watcher)).toStrictEqual(summary("idle"));
    await ask(client, "cli.launch", LAUNCH);
    expect(provider.launches.at(-1)?.conversation).toBe("c-2");
  });
});

describe("what a chat's CLI runs beside its turn", () => {
  test("stays through a new conversation, and goes as the CLI ends or starts again", async () => {
    const root = scratch();
    const { client } = await started(root);
    await ask(client, "cli.launch", LAUNCH);
    const watcher = await connected(root);
    await ask(watcher, "threads.watch", {});
    const shell = { subagents: 0, tasks: 1 };

    await report(client, "idle", { conversation: "c-1", beside: shell });
    expect(await event(watcher)).toStrictEqual(summary("idle", null, 1));
    await report(client, "working");
    expect(await event(watcher)).toStrictEqual(summary("working", null, 1));
    await report(client, "idle", { conversation: "c-2" });
    expect(await event(watcher)).toStrictEqual(summary("idle", null, 1));
    await report(client, "ended");
    expect(await event(watcher)).toStrictEqual(summary("ended"));

    await report(client, "idle", { beside: shell });
    expect(await event(watcher)).toStrictEqual(summary("idle", null, 1));
    await ask(client, "cli.launch", LAUNCH);
    expect(await event(watcher)).toStrictEqual(summary("idle"));
  });
});

describe("forgetting a chat", () => {
  test("leaves it in no conversation and no list, its CLI's last words dropped", async () => {
    const root = scratch();
    const { client, provider } = await started(root);
    await ask(client, "cli.launch", LAUNCH);
    await report(client, "working", { conversation: "c-1" });
    expect(await ask(client, "cli.forget", { chat: CHAT })).toStrictEqual({});

    expect(await report(client, "ended")).toStrictEqual({ output: "" });
    const watcher = await connected(root);
    watcher.request(1, "threads.watch", {});
    expect(await event(watcher)).toStrictEqual({ id: 1, result: [] });
    await ask(client, "cli.launch", LAUNCH);
    expect(provider.launches.at(-1)?.conversation).toBeNull();
  });
});

describe("a move of a worktree", () => {
  test("hands over the chats whose CLIs last started in its folder", async () => {
    const { client } = await started(scratch());
    const elsewhere = { cwd: "/elsewhere" };
    await ask(client, "cli.launch", { ...LAUNCH, ...elsewhere });
    await ask(client, "cli.launch", LAUNCH);
    await report(client, "idle", { conversation: "c-1" });
    const [first, second] = [{ ...elsewhere, move: "m-1" }, { cwd: "/work", move: "m-2" }];

    expect(await ask(client, "move.hold", first)).toStrictEqual({ held: true });
    expect(await ask(client, "move.handOver", first)).toStrictEqual({ piece: null });
    expect(await ask(client, "move.hold", second)).toStrictEqual({ held: true });
    expect(await ask(client, "move.handOver", second)).toStrictEqual({
      piece: { kind: "cli", chat: CHAT, provider: "fake", conversation: "c-1" },
    });
  });
});

describe("the mode a chat's CLI is in", () => {
  test("is kept as the CLI says it, for what it reports next, until the chat is forgotten",
    async () => {
      const { client } = await started(scratch());
      await ask(client, "cli.launch", LAUNCH);
      expect(await report(client, "idle", { mode: "auto" })).toStrictEqual({ output: "" });
      expect(await report(client, "working")).toStrictEqual({ output: "auto" });
      expect(await report(client, "idle", { mode: "ask" })).toStrictEqual({ output: "auto" });
      expect(await report(client, "working")).toStrictEqual({ output: "ask" });
      await ask(client, "cli.forget", { chat: CHAT });
      await ask(client, "cli.launch", LAUNCH);
      expect(await report(client, "idle")).toStrictEqual({ output: "" });
    });
});

describe("setting Koyo up in a provider's CLI", () => {
  test("is refused for a CLI that takes Koyo's tools for one chat, and so takes no setup",
    async () => {
      const { client } = await started(scratch());
      const asked = { provider: "fake", on: true };
      expect(await ask(client, "cli.setup", asked))
        .toMatchObject({ error: { code: "bad_request" } });
    });
});

describe("a provider's status", () => {
  test("says how its chats run in its own CLI", async () => {
    const { client } = await started(scratch());
    expect(await ask(client, "providers.status", { refresh: false })).toMatchObject([
      {
        provider: "fake",
        chatView: { instructions: null },
        cli: { program: "/bin/sh", setup: null },
      },
    ]);
  });
});
