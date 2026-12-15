import { Code } from "@connectrpc/connect";
import { afterEach, expect, test } from "bun:test";

import { ClientKind } from "../src/gen/koyo/chat/v1/chat_pb";
import { Failure_Code } from "../src/gen/koyo/chat/v1/records_pb";
import { NOTHING } from "../src/providers/shared/given";
import { CALLER_HEADER } from "../src/rpc/caller";
import { SESSION_HEADER } from "../src/rpc/sessions";
import { type Clients, next, overSocket, refusedWith, session } from "./support/rpc";
import { folderOf, Running } from "./support/running";
import { removeScratch, scratch } from "./support/scratch";
import { checkout, type Server, server } from "./support/server";

const OURS = "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a11";
const THEIRS = "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a12";
const HERE = "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a13";
/** A Mac of the pool, by its key in hex. */
const MAC = "ab".repeat(32);
const REPORTED = { provider: "fake", event: "idle" };
/** How a refusal is said: its code, and its `Failure`'s. */
type Said = [Code, number | undefined];
const NOT_ALLOWED: Said = [Code.PermissionDenied, Failure_Code.NOT_ALLOWED];
const NO_WINDOW: Said = [Code.FailedPrecondition, Failure_Code.APP_NOT_RUNNING];

const done: (() => void)[] = [];
afterEach(() => {
  for (const end of done.splice(0)) {
    end();
  }
  removeScratch();
});

/** What a call through the door of container `name` names: the container its caller. */
function door(name: string): { headers: Record<string, string> } {
  return { headers: { [CALLER_HEADER]: `container ${name}` } };
}

/** A server's host, and a chat of the chat view in container `ledger-fix`'s worktree. */
async function serving(): Promise<{ on: Server; host: Running; chat: string }> {
  const on = server(() => NOTHING);
  const host = await Running.start(on);
  const { thread } = await host.app.chats.createThread({
    cwd: checkout(on, "ledger-fix"),
    provider: "fake",
  });
  if (thread === undefined) {
    throw new Error("No chat was made.");
  }
  return { on, host, chat: thread.id };
}

/**
 * A window of Koyo's app on the Mac `MAC`, its session kept through the gateway on the host's
 * forwarded socket: the clients it calls with, and what each of its calls names.
 */
async function macWindow(on: Server): Promise<{ app: Clients; named: Record<string, string> }> {
  const app = overSocket(folderOf(on).forwarded);
  const caller = { [CALLER_HEADER]: `device ${MAC}` };
  const ending = new AbortController();
  const opened = app.chats.openSession(
    { kind: ClientKind.APP, release: "0.1.0" },
    { headers: caller, signal: ending.signal },
  );
  const welcome = await next(opened[Symbol.asyncIterator]());
  if (welcome.kind.case !== "welcome") {
    throw new Error("The host didn't welcome the window.");
  }
  done.push(() => {
    ending.abort();
  });
  return { app, named: { ...caller, [SESSION_HEADER]: welcome.kind.value.session } };
}

/** Which device's window acts for chat `chat` of container `name`, as the gateway asks, in hex. */
async function acting(host: Running, name: string, chat: string): Promise<string> {
  const { device } = await host.app.chats.getActingWindow({
    container: name,
    chat: { case: "threadId", value: chat },
  });
  return Buffer.from(device).toString("hex");
}

test("a container reports the CLI chats of its own alone, through its door, and calls nothing "
  + "else", async () => {
  const on = server(() => NOTHING);
  const host = await Running.start(on);
  const chats = [
    { chat: OURS, cwd: checkout(on, "ledger-fix") },
    { chat: THEIRS, cwd: checkout(on, "billing") },
    { chat: HERE, cwd: scratch() },
  ];
  for (const { chat, cwd } of chats) {
    expect((await host.app.cli.launchCliChat({ provider: "fake", chat, cwd })).launch.case)
      .toBe("ready");
  }
  const forwarded = overSocket(folderOf(on).forwarded);
  const inside = door("ledger-fix");
  expect(await forwarded.cli.reportCliChat({ ...REPORTED, chat: OURS }, inside))
    .toMatchObject({ output: "" });
  for (const chat of [THEIRS, HERE]) {
    expect(await refusedWith(forwarded.cli.reportCliChat({ ...REPORTED, chat }, inside)))
      .toStrictEqual(NOT_ALLOWED);
  }
  expect(await refusedWith(forwarded.chats.listProviders({}, inside))).toStrictEqual(NOT_ALLOWED);
  expect(await forwarded.cli.reportCliChat({ ...REPORTED, chat: THEIRS }, door("billing")))
    .toMatchObject({ output: "" });
  expect(await host.app.cli.reportCliChat({ ...REPORTED, chat: THEIRS }))
    .toMatchObject({ output: "" });
  await host.stop();
});

test("the gateway hears the Mac whose window acts for a container's chat, and that none does "
  + "while no Mac's window shows it", async () => {
  const { on, host, chat } = await serving();
  expect(await refusedWith(acting(host, "ledger-fix", chat))).toStrictEqual(NO_WINDOW);
  const here = await session(host.app, ClientKind.APP);
  const openedHere = host.app.chats.openThread({ threadId: chat }, { headers: here.header });
  await next(openedHere[Symbol.asyncIterator]());
  expect(await refusedWith(acting(host, "ledger-fix", chat))).toStrictEqual(NO_WINDOW);
  here.close();

  const mac = await macWindow(on);
  const opened = mac.app.chats.openThread({ threadId: chat }, { headers: mac.named });
  await next(opened[Symbol.asyncIterator]());
  expect(await acting(host, "ledger-fix", chat)).toBe(MAC);
  await host.stop();
});

test("the window that shows a container's CLI chat acts for it, and another container's chat or "
  + "one of this machine's is refused", async () => {
  const { on, host, chat } = await serving();
  const cwd = checkout(on, "ledger-fix");
  expect((await host.app.cli.launchCliChat({ provider: "fake", chat: OURS, cwd })).launch.case)
    .toBe("ready");
  const mac = await macWindow(on);
  await mac.app.cli.openCliChat({ chat: OURS, resume: false }, { headers: mac.named });
  const { device } = await host.app.chats.getActingWindow({
    container: "ledger-fix",
    chat: { case: "cliChatId", value: OURS },
  });
  expect(Buffer.from(device).toString("hex")).toBe(MAC);

  expect(await refusedWith(acting(host, "billing", chat))).toStrictEqual(NOT_ALLOWED);
  const { thread } = await host.app.chats.createThread({ cwd: scratch(), provider: "fake" });
  const here = thread?.id ?? "";
  expect(await refusedWith(acting(host, "ledger-fix", here))).toStrictEqual(NOT_ALLOWED);
  await host.stop();
});
