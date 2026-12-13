import { join } from "node:path";

import { afterEach, expect, test } from "bun:test";
import { z } from "zod";

import type { ClientKind } from "../src/protocol/methods";
import { RELEASE } from "../src/protocol/wire";
import { NOTHING } from "../src/providers/shared/given";
import { chatIn, greeted, joined } from "./support/door";
import type { Peer } from "./support/peer";
import { asked, folderOf, Running, socketOf } from "./support/running";
import { removeScratch } from "./support/scratch";
import { checkout, type Server, server } from "./support/server";

const encoder = new TextEncoder();
const NAME = "ledger-fix";
const CLI_CHAT = "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a11";
const CATALOG = "fa7e448f7f6ae9b3c60e4fbb32ac459ae67220b1be28bc05297536b9ad2fdc95";
const UUID = /^[\da-f]{8}-[\da-f]{4}-[\da-f]{4}-[\da-f]{4}-[\da-f]{12}$/u;

const ANOTHER_CONTAINER = "That chat isn't one of this container's.";
const OWN_SOCKET = "The host's own socket opens no pipe: a container's socket does, for its chats.";
const CONTAINERS_ONLY = "A container's socket takes its CLI chats' reports and its chats' pipes "
  + "alone.";
const APPS_ONLY = "Only Koyo's app on a Mac says which chats its windows show, and serves their "
  + "window pipes.";
const NO_WINDOW = "No Mac with this chat open is connected to this server: Koyo's window tools "
  + "act in a window that shows the chat. Its terminal tools work without one.";
const LATE = "The Mac whose window shows this chat didn't answer in time; try again.";
const CHANGED = "The window that acts for this chat changed before it answered; try again.";

/** Bytes no line reader would keep as they are: newlines, a NUL, and no UTF-8. */
const RAW = Uint8Array.from([0x0A, 0xFF, 0x00, 0xC3, 0x0A, 0x28, 0x0A, 0x80]);
const BACK = RAW.toReversed();

const Event = z.object({ event: z.string(), params: z.record(z.string(), z.unknown()) });

const done: (() => void)[] = [];
afterEach(() => {
  for (const end of done.splice(0)) {
    end();
  }
  removeScratch();
});

/**
 * A server's host whose window pipes wait `limit` ms for their app, if given, and a chat of the
 * chat view in container `NAME`'s worktree.
 */
async function serving(limit?: number): Promise<{ on: Server; host: Running; chat: string }> {
  const on = server(() => NOTHING);
  const host = await Running.start(on, limit);
  const chat = await chatIn(on, host, NAME);
  return { on, host, chat };
}

/** A client of the socket at `path` that said hello as `kind`, closed after the test. */
async function client(path: string, kind: ClientKind): Promise<Peer> {
  const peer = await greeted(path, kind);
  done.push(() => {
    peer.close();
  });
  return peer;
}

/** A client of the host's own socket that said hello as `kind`: a window of an app's, for one. */
async function connected(on: Server, kind: ClientKind): Promise<Peer> {
  return await client(folderOf(on).socket, kind);
}

/** A process of container `NAME`, at its door. */
async function inside(on: Server): Promise<Peer> {
  return await client(socketOf(on, NAME), "test");
}

/** Request `id` asking `method`, as a line's bytes. */
function line(id: number, method: string, params: unknown): Uint8Array {
  return encoder.encode(`${JSON.stringify({ id, method, params })}\n`);
}

/** What a container's process asks a window pipe of `chat` with. */
function windowOf(chat: { chat: string } | { cliChat: string }): unknown {
  return { ...chat, catalog: CATALOG, release: RELEASE };
}

/** The refusal of request `id`, `not_allowed`, saying `message`. */
function refused(id: number, message: string): unknown {
  return { id, error: { code: "not_allowed", message } };
}

/** The next answer `peer` is sent, past the events before it, none of them a `pipe.wanted`. */
async function answer(peer: Peer): Promise<unknown> {
  let next = await peer.line();
  let event = Event.safeParse(next);
  while (event.success) {
    expect(event.data.event).not.toBe("pipe.wanted");
    next = await peer.line();
    event = Event.safeParse(next);
  }
  return next;
}

/** What `peer` is answered asking `method`, as request `id`. */
async function ask(peer: Peer, id: number, method: string, params: unknown): Promise<unknown> {
  peer.request(id, method, params);
  return await answer(peer);
}

/** What the next `pipe.wanted` `peer` is sent says, past the other events. */
async function wanted(peer: Peer): Promise<Record<string, unknown>> {
  let event = Event.parse(await peer.line());
  while (event.event !== "pipe.wanted") {
    event = Event.parse(await peer.line());
  }
  return event.params;
}

/** The id of the pipe a `pipe.wanted` asks for. */
function pipeOf(wish: Record<string, unknown>): string {
  return z.string().regex(UUID).parse(wish["pipe"]);
}

/** `peer` was asked for no window pipe: none came before its answer to a pipe that waits not. */
async function noneWanted(peer: Peer, id: number): Promise<void> {
  expect(await ask(peer, id, "pipe.serve", { pipe: "none" })).toMatchObject({ id, error: {} });
}

/** `peer` opens the chat, as a window does as it comes to show it, or `since` comes back to it. */
async function opens(peer: Peer, chat: string, since: number | null = null): Promise<void> {
  const params = { threadId: chat, sinceSeq: since };
  expect(await ask(peer, 1, "threads.open", params))
    .toMatchObject({ id: 1, result: { thread: { id: chat } } });
}

/** `peer` acts on the chat: a pane of its window comes to show it. */
async function acts(peer: Peer, chat: string): Promise<void> {
  expect(await ask(peer, 2, "threads.tab", { threadId: chat, open: true }))
    .toStrictEqual({ id: 2, result: {} });
}

/** The connection an app dialed back on to serve window pipe `pipe`, served. */
async function serves(on: Server, pipe: string): Promise<Peer> {
  const app = await connected(on, "app");
  expect(await ask(app, 1, "pipe.serve", { pipe })).toStrictEqual({ id: 1, result: {} });
  return app;
}

/** `peer` refuses window pipe `pipe`, as an app whose window lost the chat's worktree does. */
async function refuses(peer: Peer, pipe: string): Promise<void> {
  const error = { code: "not_found", message: "Koyo's window doesn't show that worktree." };
  expect(await ask(peer, 9, "pipe.refuse", { pipe, error })).toStrictEqual({ id: 9, result: {} });
}

test("a window pipe is asked for a chat of the container alone, on its own socket: another "
  + "container's chat and the host's own socket are refused, and no window is asked", async () => {
  const { on, host, chat } = await serving();
  const theirs = await chatIn(on, host, "billing");
  const app = await connected(on, "app");
  await opens(app, chat);
  await opens(app, theirs);
  await acts(app, theirs);
  const door = await inside(on);

  expect(await ask(door, 1, "pipe.window", windowOf({ chat: theirs })))
    .toStrictEqual(refused(1, ANOTHER_CONTAINER));
  expect(await ask(door, 2, "pipe.window", windowOf({ cliChat: CLI_CHAT })))
    .toStrictEqual(refused(2, ANOTHER_CONTAINER));
  expect(await ask(app, 3, "pipe.window", windowOf({ chat })))
    .toStrictEqual(refused(3, OWN_SOCKET));
  await noneWanted(app, 4);
  expect(door.isClosed).toBe(false);
  await host.stop();
});

test("pipe.wanted goes to the app window that acted on the chat last, and to it alone: never "
  + "to a phone or a service of Koyo's that acted later, nor to a window that only came back to "
  + "the chat", async () => {
  const { on, host, chat } = await serving();
  const first = await connected(on, "app");
  await opens(first, chat);
  await acts(first, chat);
  const phone = await connected(on, "mobile");
  const service = await connected(on, "koyo");
  for (const peer of [phone, service]) {
    await opens(peer, chat);
    await acts(peer, chat);
  }
  const back = await connected(on, "app");
  await opens(back, chat, 0);

  const door = await inside(on);
  door.request(1, "pipe.window", windowOf({ chat }));
  const wish = await wanted(first);
  expect(wish).toStrictEqual({
    pipe: expect.stringMatching(UUID),
    chat,
    worktree: join(on.work, NAME),
    catalog: CATALOG,
    release: RELEASE,
  });
  await noneWanted(phone, 10);
  await noneWanted(service, 11);
  await noneWanted(back, 12);

  await refuses(first, pipeOf(wish));
  await door.hungUp();
  await host.stop();
});

test("with no act on the chat, the window that has had it open longest is asked; as it closes "
  + "the chat unanswered, the container is told the window changed, and the next pipe goes to "
  + "the other", async () => {
  const { on, host, chat } = await serving();
  const longest = await connected(on, "app");
  await opens(longest, chat);
  const later = await connected(on, "app");
  await opens(later, chat);

  const door = await inside(on);
  door.request(1, "pipe.window", windowOf({ chat }));
  await wanted(longest);
  await noneWanted(later, 10);
  expect(await ask(longest, 3, "threads.close", { threadId: chat }))
    .toStrictEqual({ id: 3, result: {} });
  expect(await door.line()).toStrictEqual({
    id: 1,
    error: { code: "app_not_running", message: CHANGED, retryable: true },
  });
  await door.hungUp();

  const again = await inside(on);
  again.request(1, "pipe.window", windowOf({ chat }));
  await refuses(later, pipeOf(await wanted(later)));
  await noneWanted(longest, 11);
  await again.hungUp();
  await host.stop();
});

test("with no app window showing the chat, the container is told so, app_not_running and "
  + "retryable, and its connection ends", async () => {
  const { on, host, chat } = await serving();
  const phone = await connected(on, "mobile");
  await opens(phone, chat);
  await acts(phone, chat);

  const door = await inside(on);
  expect(await ask(door, 1, "pipe.window", windowOf({ chat }))).toStrictEqual({
    id: 1,
    error: { code: "app_not_running", message: NO_WINDOW, retryable: true },
  });
  await door.hungUp();
  await noneWanted(phone, 10);
  await host.stop();
});

test("a served window pipe joins the container's process to the app that dialed back, the "
  + "bytes each sent past its request first, bytes going both ways as they are until the app "
  + "hangs up", async () => {
  const { on, host, chat } = await serving();
  const window = await connected(on, "app");
  await opens(window, chat);

  const door = await inside(on);
  door.write(joined(line(1, "pipe.window", windowOf({ chat })), RAW));
  const pipe = pipeOf(await wanted(window));
  const app = await connected(on, "app");
  app.write(joined(line(1, "pipe.serve", { pipe }), BACK));
  expect(await app.line()).toStrictEqual({ id: 1, result: {} });
  expect(await door.line()).toStrictEqual({ id: 1, result: {} });
  expect(await app.bytes(RAW.length)).toStrictEqual(RAW);
  expect(await door.bytes(BACK.length)).toStrictEqual(BACK);

  door.write(BACK);
  expect(await app.bytes(BACK.length)).toStrictEqual(BACK);
  app.write(RAW);
  expect(await door.bytes(RAW.length)).toStrictEqual(RAW);

  app.close();
  await door.hungUp();
  await noneWanted(window, 10);
  await host.stop();
});

test("the app's refusal is what the container is told; a pipe left unanswered past the limit "
  + "is app_not_running, retryable; and an answer to a pipe that no longer waits finds none, "
  + "the app's connection staying", async () => {
  const { on, host, chat } = await serving(1000);
  const window = await connected(on, "app");
  await opens(window, chat);

  const door = await inside(on);
  door.request(1, "pipe.window", windowOf({ chat }));
  const first = pipeOf(await wanted(window));
  const error = {
    code: "not_found",
    message: "Koyo's window hasn't heard its chats from the agent host yet; try again in a moment.",
    retryable: true,
  };
  expect(await ask(window, 3, "pipe.refuse", { pipe: first, error }))
    .toStrictEqual({ id: 3, result: {} });
  expect(await door.line()).toStrictEqual({ id: 1, error });
  await door.hungUp();

  const late = await inside(on);
  late.request(1, "pipe.window", windowOf({ chat }));
  const second = pipeOf(await wanted(window));
  expect(await late.line()).toStrictEqual({
    id: 1,
    error: { code: "app_not_running", message: LATE, retryable: true },
  });
  await late.hungUp();
  expect(await ask(window, 4, "pipe.serve", { pipe: second })).toStrictEqual({
    id: 4,
    error: { code: "not_found", message: `No pipe ${second} waits to be served.` },
  });
  expect(await ask(window, 5, "pipe.refuse", { pipe: first, error })).toStrictEqual({
    id: 5,
    error: { code: "not_found", message: `No pipe ${first} waits to be served.` },
  });
  expect(window.isClosed).toBe(false);
  await host.stop();
});

test("a second window pipe for a chat ends the one before at both its ends", async () => {
  const { on, host, chat } = await serving();
  const window = await connected(on, "app");
  await opens(window, chat);
  const door = await inside(on);
  door.request(1, "pipe.window", windowOf({ chat }));
  const app = await serves(on, pipeOf(await wanted(window)));
  expect(await door.line()).toStrictEqual({ id: 1, result: {} });

  const next = await inside(on);
  next.request(1, "pipe.window", windowOf({ chat }));
  const pipe = pipeOf(await wanted(window));
  await door.hungUp();
  await app.hungUp();
  const nextApp = await serves(on, pipe);
  expect(await next.line()).toStrictEqual({ id: 1, result: {} });
  next.write(RAW);
  expect(await nextApp.bytes(RAW.length)).toStrictEqual(RAW);
  expect(nextApp.isClosed).toBe(false);
  await host.stop();
});

test("one dial at a time: a window pipe asked while the chat's last one waits for its app is "
  + "asked of the window only once that one is served, which it then ends", async () => {
  const { on, host, chat } = await serving();
  const window = await connected(on, "app");
  await opens(window, chat);
  const door = await inside(on);
  door.request(1, "pipe.window", windowOf({ chat }));
  const first = pipeOf(await wanted(window));
  const next = await inside(on);
  next.request(1, "pipe.window", windowOf({ chat }));
  await noneWanted(window, 10);
  await noneWanted(window, 11);

  const app = await serves(on, first);
  expect(await door.line()).toStrictEqual({ id: 1, result: {} });
  const pipe = pipeOf(await wanted(window));
  expect(pipe).not.toBe(first);
  await door.hungUp();
  await app.hungUp();
  await refuses(window, pipe);
  expect(await next.line()).toMatchObject({ id: 1, error: { code: "not_found" } });
  await next.hungUp();
  await host.stop();
});

test("another window acting on the chat ends its pipe, and the next pipe goes to that window",
  async () => {
    const { on, host, chat } = await serving();
    const first = await connected(on, "app");
    await opens(first, chat);
    await acts(first, chat);
    const second = await connected(on, "app");
    await opens(second, chat);
    const door = await inside(on);
    door.request(1, "pipe.window", windowOf({ chat }));
    const app = await serves(on, pipeOf(await wanted(first)));
    expect(await door.line()).toStrictEqual({ id: 1, result: {} });

    const update = { threadId: chat, title: "Fix the build" };
    expect(await ask(second, 3, "threads.update", update)).toMatchObject({ id: 3, result: {} });
    await door.hungUp();
    await app.hungUp();

    const next = await inside(on);
    next.request(1, "pipe.window", windowOf({ chat }));
    await refuses(second, pipeOf(await wanted(second)));
    await noneWanted(first, 10);
    await next.hungUp();
    await host.stop();
  });

test("a CLI chat's window: cli.open acts unless it resumes, cli.close takes the window out, "
  + "only an app says either, and the container's end hanging up ends the app's", async () => {
  const { on, host } = await serving();
  const params = { provider: "fake", chat: CLI_CHAT, cwd: checkout(on, NAME) };
  expect(await asked(host.app, 2, "cli.launch", params)).toMatchObject({ result: {} });
  const theirs = { pipe: "none", error: { code: "internal", message: "No." } };
  const appsOnly: [string, unknown][] = [
    ["cli.open", { chat: CLI_CHAT, resume: false }],
    ["cli.close", { chat: CLI_CHAT }],
    ["pipe.serve", { pipe: "none" }],
    ["pipe.refuse", theirs],
  ];
  const phone = await connected(on, "mobile");
  const door = await inside(on);
  for (const [at, [method, asking]] of appsOnly.entries()) {
    expect(await ask(phone, at, method, asking)).toStrictEqual(refused(at, APPS_ONLY));
    expect(await ask(door, at, method, asking)).toStrictEqual(refused(at, CONTAINERS_ONLY));
  }

  const acting = await connected(on, "app");
  expect(await ask(acting, 1, "cli.open", { chat: CLI_CHAT, resume: false }))
    .toStrictEqual({ id: 1, result: {} });
  const back = await connected(on, "app");
  expect(await ask(back, 1, "cli.open", { chat: CLI_CHAT, resume: true }))
    .toStrictEqual({ id: 1, result: {} });
  door.request(5, "pipe.window", windowOf({ cliChat: CLI_CHAT }));
  const wish = await wanted(acting);
  expect(wish).toStrictEqual({
    pipe: expect.stringMatching(UUID),
    cliChat: CLI_CHAT,
    worktree: join(on.work, NAME),
    catalog: CATALOG,
    release: RELEASE,
  });
  await noneWanted(back, 10);
  const app = await serves(on, pipeOf(wish));
  expect(await door.line()).toStrictEqual({ id: 5, result: {} });
  door.close();
  await app.hungUp();

  const next = await inside(on);
  next.request(1, "pipe.window", windowOf({ cliChat: CLI_CHAT }));
  await wanted(acting);
  expect(await ask(acting, 2, "cli.close", { chat: CLI_CHAT }))
    .toStrictEqual({ id: 2, result: {} });
  expect(await next.line()).toStrictEqual({
    id: 1,
    error: { code: "app_not_running", message: CHANGED, retryable: true },
  });
  const last = await inside(on);
  last.request(1, "pipe.window", windowOf({ cliChat: CLI_CHAT }));
  await refuses(back, pipeOf(await wanted(back)));
  await last.hungUp();
  await host.stop();
});

test("a window pipe whose reader stops reading holds its writer back, and ends nothing",
  async () => {
    const { on, host, chat } = await serving();
    const window = await connected(on, "app");
    await opens(window, chat);
    const door = await inside(on);
    door.request(1, "pipe.window", windowOf({ chat }));
    const app = await serves(on, pipeOf(await wanted(window)));
    expect(await door.line()).toStrictEqual({ id: 1, result: {} });

    app.pause();
    const request = door.written;
    const piece = new Uint8Array(1024 * 1024).map((_, at) => at % 251);
    const pieces = 16;
    for (let at = 0; at < pieces; at += 1) {
      door.write(piece);
    }
    let before = -1;
    while (door.written !== before) {
      before = door.written;
      await Bun.sleep(250);
    }
    expect(door.written - request).toBeLessThan((pieces * piece.length) / 4);
    expect(app.isClosed).toBe(false);

    app.resume();
    for (let at = 0; at < pieces; at += 1) {
      expect(await app.bytes(piece.length)).toStrictEqual(piece);
    }
    expect(door.written - request).toBe(pieces * piece.length);
    await host.stop();
  }, 60_000);
