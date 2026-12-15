import { mkdirSync, writeFileSync } from "node:fs";

import type { JsonValue } from "@bufbuild/protobuf";
import { Code, ConnectError } from "@connectrpc/connect";
import { afterEach, describe, expect, test } from "bun:test";

import { CliChats } from "../src/cli/chats";
import { folder } from "../src/daemon/folder";
import type { FollowThreadsResponse } from "../src/gen/koyo/chat/v1/chat_pb";
import { CliChatState, Mode } from "../src/gen/koyo/chat/v1/records_pb";
import { CliChatId, newId } from "../src/protocol/ids";
import type { AntigravityProfileConfig } from "../src/protocol/methods";
import type { FakeProvider } from "../src/providers/fake";
import {
  noProvider,
  type Provider,
  providerReport,
  refusingChatView,
} from "../src/providers/provider";
import { json } from "../src/rpc/convert/values";
import { Store } from "../src/store/store";
import { ignore } from "./support/handlers";
import { assemble, KOYO, stopAssembled } from "./support/host";
import { PLACES } from "./support/places";
import { type Clients, inProcess, next } from "./support/rpc";
import { removeScratch, scratch } from "./support/scratch";

interface Started {
  readonly provider: FakeProvider;
  readonly client: Clients;
  /** Stops the host, as one that exits does: its store is closed. */
  readonly stop: () => void;
}

afterEach(() => {
  stopAssembled();
  removeScratch();
});

/** An Antigravity profile the machine runs. */
const PROFILE: AntigravityProfileConfig = {
  id: "work",
  dir: "/profiles/work",
  authMethod: "oauth_personal",
  gcpProject: null,
  gcpLocation: null,
};

/**
 * A host serving `root`, put together as the daemon puts one together, and a client of it. One
 * started again in the same folder has what the one before kept.
 */
function started(root: string): Started {
  const host = assemble([], false, root);
  return { provider: host.provider, client: inProcess(host.served), stop: host.stop };
}

const CHAT = "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a11";
const LAUNCH = { provider: "fake", chat: CHAT, cwd: "/work" };

/** Writes `root`'s `machine.json` as Koyo on the machine would. */
function machine(root: string, said: object): void {
  mkdirSync(root, { recursive: true });
  writeFileSync(folder(root).machine, JSON.stringify(said));
}

/** What the fake CLI of the chat reports, in the state `state`. */
async function report(client: Clients, state: string, payload: JsonValue = {}): Promise<string> {
  const asked = { provider: "fake", chat: CHAT, event: state, payload: json(payload) };
  return (await client.cli.reportCliChat(asked)).output;
}

/** Whether the host starts the chat's CLI. */
async function launched(client: Clients, asked = LAUNCH): Promise<string | undefined> {
  return (await client.cli.launchCliChat(asked)).launch.case;
}

/** The chats a client that follows them is told of first, then each change. */
type Following = AsyncIterator<FollowThreadsResponse>;

/** A client of `client`'s host that follows the chats, and what it's told first. */
async function following(client: Clients): Promise<[Following, FollowThreadsResponse]> {
  const told = client.chats.followThreads({})[Symbol.asyncIterator]();
  const first = await told.next();
  if (first.done === true) {
    throw new Error("The host told nothing.");
  }
  return [told, first.value];
}

/** The next change `watcher` is told: a CLI chat's summary, as lists show it. */
async function event(watcher: Following): Promise<unknown> {
  const { kind } = await next(watcher);
  return kind.case === "event" ? kind.value.kind : kind;
}

function summary(state: CliChatState, said?: string, tasks = 0): object {
  const beside = { subagents: 0n, tasks: BigInt(tasks) };
  const value = { chat: CHAT, provider: "fake", state, beside };
  return { case: "cliSummary", value: said === undefined ? value : { ...value, said } };
}

/** The code a refusal of `call` came with. */
async function refusal(call: Promise<unknown>): Promise<Code> {
  try {
    await call;
  } catch (error) {
    return ConnectError.from(error).code;
  }
  throw new Error("The call was answered.");
}

describe("starting a chat's CLI", () => {
  test("on a host nobody has spoken to goes by the defaults and what the machine says",
    async () => {
      const root = scratch();
      machine(root, { cli: { fake: { arguments: ["--verbose"], environment: { A: "1" } } } });
      const { client, provider } = started(root);
      expect((await client.cli.launchCliChat(LAUNCH)).launch).toMatchObject({
        case: "ready",
        value: { program: "/bin/sh" },
      });
      expect(provider.launches).toStrictEqual([{
        cwd: "/work",
        conversation: null,
        ask: null,
        koyo: { program: KOYO, dataDir: folder(root).data, door: null },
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
    const { client, provider } = started(scratch());
    await client.cli.askCliChat({ chat: CHAT, text: "Fix the build" });
    await launched(client);
    await launched(client);
    expect(provider.launches.map((launch) => launch.ask)).toStrictEqual(["Fix the build", null]);
  });

  test("what a chat was asked waits for a start that isn't refused", async () => {
    const { client, provider } = started(scratch());
    await client.cli.askCliChat({ chat: CHAT, text: "Fix the build" });
    provider.refuseLaunch = "Fake isn't installed.";
    await launched(client);
    provider.refuseLaunch = undefined;
    await launched(client);
    expect(provider.launches.map((launch) => launch.ask)).toStrictEqual(["Fix the build"]);
  });

  test("the preferences a client set outlive the host, for one a chat's CLI starts", async () => {
    const root = scratch();
    const first = started(root);
    await first.client.chats.setPreferences({ preferences: { defaultMode: Mode.AUTO } });
    first.stop();

    const second = started(root);
    expect(second.provider.config)
      .toMatchObject({ defaultMode: "auto", instructions: false, koyoTools: null });
    expect(await launched(second.client)).toBe("ready");
  });

  test("a client's preferences can't move what the machine runs", async () => {
    const root = scratch();
    machine(root, { antigravityProfile: PROFILE, cli: { fake: { arguments: ["--safe"] } } });
    const { client, provider } = started(root);
    const cli = { fake: { model: "big" } };
    const preferences = { koyoTools: true, instructions: true, cli };
    await client.chats.setPreferences({ preferences });
    expect(provider.config).toMatchObject({ antigravityProfile: PROFILE, koyoTools: KOYO });
    expect(provider.config?.cli["fake"]).toMatchObject({ model: "big", arguments: ["--safe"] });
  });

  test("the machine's settings change once the host is asked to read them again", async () => {
    const root = scratch();
    const { client, provider } = started(root);
    machine(root, { antigravityProfile: PROFILE });
    expect(provider.config?.antigravityProfile).toBeNull();
    await client.chats.reloadMachine({});
    expect(provider.config?.antigravityProfile).toStrictEqual(PROFILE);
  });

  test("a provider's refusal is the answer, and a provider the host lacks an error", async () => {
    const { client, provider } = started(scratch());
    provider.refuseLaunch = "Fake isn't installed.";
    expect((await client.cli.launchCliChat(LAUNCH)).launch)
      .toStrictEqual({ case: "refused", value: "Fake isn't installed." });
    expect(await refusal(client.cli.launchCliChat({ ...LAUNCH, provider: "nobody" })))
      .toBe(Code.FailedPrecondition);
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
      koyo: { program: KOYO, dataDir: "/data", door: null },
      places: PLACES,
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
    const { client } = started(scratch());
    await launched(client);
    const [watcher, now] = await following(client);
    expect(now)
      .toMatchObject({ kind: { case: "threads", value: { summaries: [], cliChats: [] } } });

    expect(await report(client, "idle", { conversation: "c-1" })).toBe("");
    expect(await event(watcher)).toMatchObject(summary(CliChatState.IDLE));
    await report(client, "working");
    expect(await event(watcher)).toMatchObject(summary(CliChatState.WORKING));
    await report(client, "working");
    await report(client, "needs_you");
    expect(await event(watcher)).toMatchObject(summary(CliChatState.NEEDS_YOU));
    await report(client, "idle", { said: "Heard you." });
    expect(await event(watcher)).toMatchObject(summary(CliChatState.IDLE, "Heard you."));
  });

  test("a client that starts to follow is told each chat heard from first", async () => {
    const { client } = started(scratch());
    await launched(client);
    await report(client, "working");
    const [, now] = await following(client);
    expect(now).toMatchObject({
      kind: { case: "threads", value: { cliChats: [{ chat: CHAT, state: CliChatState.WORKING }] } },
    });
  });

  test("the conversation it says is the one the chat starts in, a restart later", async () => {
    const root = scratch();
    const first = started(root);
    await launched(first.client);
    await report(first.client, "idle", { conversation: "c-1" });
    await launched(first.client);
    expect(first.provider.launches.map((chat) => chat.conversation)).toStrictEqual([null, "c-1"]);
    first.stop();

    const second = started(root);
    await launched(second.client);
    expect(second.provider.launches.map((chat) => chat.conversation)).toStrictEqual(["c-1"]);
  });

  test("a conversation that starts under a running chat replaces the one before", async () => {
    const { client, provider } = started(scratch());
    await launched(client);
    await report(client, "idle", { conversation: "c-1", said: "From the first." });
    const [watcher, now] = await following(client);
    expect(now).toMatchObject({
      kind: { case: "threads", value: { cliChats: [{ said: "From the first." }] } },
    });

    await report(client, "idle", { conversation: "c-2" });
    expect(await event(watcher)).toMatchObject(summary(CliChatState.IDLE));
    await launched(client);
    expect(provider.launches.at(-1)?.conversation).toBe("c-2");
  });
});

describe("what a chat's CLI runs beside its turn", () => {
  test("stays through a new conversation, and goes as the CLI ends or starts again", async () => {
    const { client } = started(scratch());
    await launched(client);
    const [watcher] = await following(client);
    const shell = { subagents: 0, tasks: 1 };

    await report(client, "idle", { conversation: "c-1", beside: shell });
    expect(await event(watcher)).toMatchObject(summary(CliChatState.IDLE, undefined, 1));
    await report(client, "working");
    expect(await event(watcher)).toMatchObject(summary(CliChatState.WORKING, undefined, 1));
    await report(client, "idle", { conversation: "c-2" });
    expect(await event(watcher)).toMatchObject(summary(CliChatState.IDLE, undefined, 1));
    await report(client, "ended");
    expect(await event(watcher)).toMatchObject(summary(CliChatState.ENDED));

    await report(client, "idle", { beside: shell });
    expect(await event(watcher)).toMatchObject(summary(CliChatState.IDLE, undefined, 1));
    await launched(client);
    expect(await event(watcher)).toMatchObject(summary(CliChatState.IDLE));
  });
});

describe("forgetting a chat", () => {
  test("leaves it in no conversation and no list, its CLI's last words dropped", async () => {
    const { client, provider } = started(scratch());
    await launched(client);
    await report(client, "working", { conversation: "c-1" });
    await client.cli.forgetCliChat({ chat: CHAT });

    expect(await report(client, "ended")).toBe("");
    const [, now] = await following(client);
    expect(now).toMatchObject({ kind: { case: "threads", value: { cliChats: [] } } });
    await launched(client);
    expect(provider.launches.at(-1)?.conversation).toBeNull();
  });
});

describe("a move of a worktree", () => {
  test("hands over the chats whose CLIs last started in its folder", async () => {
    const { client } = started(scratch());
    const elsewhere = { cwd: "/elsewhere" };
    await launched(client, { ...LAUNCH, ...elsewhere });
    await launched(client);
    await report(client, "idle", { conversation: "c-1" });
    const [first, second] = [{ ...elsewhere, move: "m-1" }, { cwd: "/work", move: "m-2" }];
    const handed = async (holding: typeof first): Promise<unknown[]> => {
      const held = [];
      for await (const { kind } of client.moves.holdFolder(holding)) {
        held.push(kind);
      }
      expect(held).toStrictEqual([{ case: "held", value: true }]);
      const pieces = [];
      for await (const { piece } of client.moves.handOver(holding)) {
        pieces.push(piece?.kind);
      }
      return pieces;
    };

    expect(await handed(first)).toStrictEqual([]);
    expect(await handed(second)).toMatchObject([
      { case: "cli", value: { chat: CHAT, provider: "fake", conversation: "c-1" } },
    ]);
  });
});

describe("the mode a chat's CLI is in", () => {
  test("is kept as the CLI says it, for what it reports next, until the chat is forgotten",
    async () => {
      const { client } = started(scratch());
      await launched(client);
      expect(await report(client, "idle", { mode: "auto" })).toBe("");
      expect(await report(client, "working")).toBe("auto");
      expect(await report(client, "idle", { mode: "ask" })).toBe("auto");
      expect(await report(client, "working")).toBe("ask");
      await client.cli.forgetCliChat({ chat: CHAT });
      await launched(client);
      expect(await report(client, "idle")).toBe("");
    });
});

describe("setting Koyo up in a provider's CLI", () => {
  test("is refused for a CLI that takes Koyo's tools for one chat, and so takes no setup",
    async () => {
      const { client } = started(scratch());
      expect(await refusal(client.cli.setUpCli({ provider: "fake", on: true })))
        .toBe(Code.InvalidArgument);
    });
});

describe("a provider's status", () => {
  test("says how its chats run in its own CLI", async () => {
    const { client } = started(scratch());
    expect(await client.chats.listProviders({ refresh: false })).toMatchObject({
      providers: [{ provider: "fake", chatView: {}, cli: { program: "/bin/sh", setup: 0 } }],
    });
  });
});
