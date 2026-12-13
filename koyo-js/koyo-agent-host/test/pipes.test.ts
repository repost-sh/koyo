import { mkdirSync } from "node:fs";
import { join } from "node:path";

import { afterEach, expect, test } from "bun:test";

import { NOTHING } from "../src/providers/shared/given";
import { chatIn, greeted, joined } from "./support/door";
import { Listener, type Peer } from "./support/peer";
import { asked, Running, socketOf } from "./support/running";
import { removeScratch } from "./support/scratch";
import { checkout, type Server, server } from "./support/server";

const encoder = new TextEncoder();
const CLI_CHAT = "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a11";
const REFUSED = { error: { code: "not_allowed" } };

/** Bytes no line reader would keep as they are: newlines, a NUL, and no UTF-8. */
const RAW = Uint8Array.from([0x0A, 0xFF, 0x00, 0xC3, 0x0A, 0x28, 0x0A, 0x80]);

const done: (() => void)[] = [];
afterEach(() => {
  for (const end of done.splice(0)) {
    end();
  }
  removeScratch();
});

/**
 * A server's host, and a stand-in for its terminal daemon's socket for containers, where the
 * daemon has it in the server's data folder (`TermDir::contained`).
 */
async function serving(): Promise<{ on: Server; host: Running; terminals: Listener }> {
  const on = server(() => NOTHING);
  const host = await Running.start(on);
  const folder = join(on.data, "term");
  mkdirSync(folder, { recursive: true });
  const terminals = new Listener(join(folder, "contained.sock"));
  done.push(() => {
    terminals.stop();
  });
  return { on, host, terminals };
}

/** A client of container `name`'s socket, said hello. */
async function inside(on: Server, name: string): Promise<Peer> {
  const peer = await greeted(socketOf(on, name), "test");
  done.push(() => {
    peer.close();
  });
  return peer;
}

/** The line the terminal daemon is told, naming container `name`'s worktree. */
function lineFor(on: Server, name: string): Uint8Array {
  return encoder.encode(`${JSON.stringify({ worktree: join(on.work, name) })}\n`);
}

test("a chat of the container is piped to the terminal daemon, behind the line naming the "
  + "container's worktree, bytes going both ways as they are until the daemon hangs up",
async () => {
  const { on, host, terminals } = await serving();
  const chat = await chatIn(on, host, "ledger-fix");
  const client = await inside(on, "ledger-fix");

  const request = encoder.encode(
    `${JSON.stringify({ id: 1, method: "pipe.terminals", params: { chat } })}\n`,
  );
  client.write(joined(request, RAW));
  expect(await client.line()).toStrictEqual({ id: 1, result: {} });
  const daemon = await terminals.peer(0);
  const line = lineFor(on, "ledger-fix");
  expect(await daemon.bytes(line.length + RAW.length)).toStrictEqual(joined(line, RAW));

  client.write(RAW.toReversed());
  expect(await daemon.bytes(RAW.length)).toStrictEqual(RAW.toReversed());
  daemon.write(RAW);
  expect(await client.bytes(RAW.length)).toStrictEqual(RAW);

  daemon.close();
  await client.hungUp();
  await host.stop();
});

test("a CLI chat of the container is piped too, and its client hanging up ends the daemon's "
  + "end", async () => {
  const { on, host, terminals } = await serving();
  const params = { provider: "fake", chat: CLI_CHAT, cwd: checkout(on, "ledger-fix") };
  expect(await asked(host.app, 1, "cli.launch", params)).toMatchObject({ result: {} });
  const client = await inside(on, "ledger-fix");

  client.request(1, "pipe.terminals", { cliChat: CLI_CHAT });
  expect(await client.line()).toStrictEqual({ id: 1, result: {} });
  const daemon = await terminals.peer(0);
  const line = lineFor(on, "ledger-fix");
  expect(await daemon.bytes(line.length)).toStrictEqual(line);

  client.close();
  await daemon.hungUp();
  await host.stop();
});

test("a chat of another container, or of none, isn't piped, nor is any on the host's own "
  + "socket", async () => {
  const { on, host, terminals } = await serving();
  const ours = await chatIn(on, host, "ledger-fix");
  const theirs = await chatIn(on, host, "billing");
  const client = await inside(on, "ledger-fix");

  client.request(1, "pipe.terminals", { chat: theirs });
  expect(await client.line()).toMatchObject({ id: 1, ...REFUSED });
  client.request(2, "pipe.terminals", { cliChat: CLI_CHAT });
  expect(await client.line()).toMatchObject({ id: 2, ...REFUSED });
  expect(await asked(host.app, 2, "pipe.terminals", { chat: ours }))
    .toMatchObject({ id: 2, ...REFUSED });
  expect(await asked(host.app, 3, "pipe.terminals", { chat: theirs }))
    .toMatchObject({ id: 3, ...REFUSED });

  client.request(3, "pipe.terminals", { chat: ours });
  expect(await client.line()).toStrictEqual({ id: 3, result: {} });
  expect(terminals.peers).toHaveLength(1);
  await host.stop();
});

test("a second pipe for a chat ends the one before", async () => {
  const { on, host, terminals } = await serving();
  const chat = await chatIn(on, host, "ledger-fix");
  const first = await inside(on, "ledger-fix");
  first.request(1, "pipe.terminals", { chat });
  expect(await first.line()).toStrictEqual({ id: 1, result: {} });
  const second = await inside(on, "ledger-fix");
  second.request(1, "pipe.terminals", { chat });
  expect(await second.line()).toStrictEqual({ id: 1, result: {} });

  await first.hungUp();
  await (await terminals.peer(0)).hungUp();
  const daemon = await terminals.peer(1);
  daemon.write(RAW);
  expect(await second.bytes(RAW.length)).toStrictEqual(RAW);
  expect(second.isClosed).toBe(false);
  await host.stop();
});

test("a pipe whose reader stops reading holds its writer back, and ends nothing", async () => {
  const { on, host, terminals } = await serving();
  const chat = await chatIn(on, host, "ledger-fix");
  const client = await inside(on, "ledger-fix");
  client.request(1, "pipe.terminals", { chat });
  expect(await client.line()).toStrictEqual({ id: 1, result: {} });
  const daemon = await terminals.peer(0);
  const line = lineFor(on, "ledger-fix");
  await daemon.bytes(line.length);

  client.pause();
  const piece = new Uint8Array(1024 * 1024).map((_, at) => at % 251);
  const pieces = 64;
  for (let at = 0; at < pieces; at += 1) {
    daemon.write(piece);
  }
  let before = -1;
  while (daemon.written !== before) {
    before = daemon.written;
    await Bun.sleep(250);
  }
  expect(daemon.written).toBeLessThan((pieces * piece.length) / 4);
  expect(client.isClosed).toBe(false);

  client.resume();
  for (let at = 0; at < pieces; at += 1) {
    expect(await client.bytes(piece.length)).toStrictEqual(piece);
  }
  expect(daemon.written).toBe(pieces * piece.length);
  await host.stop();
}, 60_000);
