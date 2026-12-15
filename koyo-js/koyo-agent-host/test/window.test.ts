import { afterEach, expect, test } from "bun:test";

import { ClientKind } from "../src/gen/koyo/chat/v1/chat_pb";
import { NOTHING } from "../src/providers/shared/given";
import { chatIn, greeted } from "./support/door";
import type { Peer } from "./support/peer";
import { session } from "./support/rpc";
import { Running, socketOf } from "./support/running";
import { removeScratch } from "./support/scratch";
import { type Server, server } from "./support/server";

const NAME = "ledger-fix";

const ANOTHER_CONTAINER = "That chat isn't one of this container's.";
const NO_MAC = "No Mac can act for this chat's window tools from this server: Koyo's window "
  + "tools act in a Mac's window that shows the chat. Its terminal tools work without one.";

const done: (() => void)[] = [];
afterEach(() => {
  for (const end of done.splice(0)) {
    end();
  }
  removeScratch();
});

/** A server's host, and a chat of the chat view in container `NAME`'s worktree. */
async function serving(): Promise<{ on: Server; host: Running; chat: string }> {
  const on = server(() => NOTHING);
  const host = await Running.start(on);
  const chat = await chatIn(on, host, NAME);
  return { on, host, chat };
}

/** A process of container `name`, at its door. */
async function inside(on: Server, name = NAME): Promise<Peer> {
  const peer = await greeted(socketOf(on, name));
  done.push(() => {
    peer.close();
  });
  return peer;
}

test("a window pipe of the container's chat is refused, app_not_running, and ends the "
  + "connection: no Mac can act for a chat on a door until the gateway keeps them", async () => {
  const { on, host, chat } = await serving();
  const window = await session(host.app, ClientKind.APP);
  const opened = host.app.chats.openThread({ threadId: chat }, { headers: window.header });
  await opened[Symbol.asyncIterator]().next();
  const door = await inside(on);
  door.request(1, "pipe.window", { chat });
  expect(await door.line()).toStrictEqual({
    id: 1,
    error: { code: "app_not_running", message: NO_MAC },
  });
  await door.hungUp();
  window.close();
  await host.stop();
});

test("a window pipe of another container's chat is refused as that", async () => {
  const { on, host, chat } = await serving();
  await chatIn(on, host, "billing");
  const door = await inside(on, "billing");
  door.request(1, "pipe.window", { chat });
  expect(await door.line()).toStrictEqual({
    id: 1,
    error: { code: "not_allowed", message: ANOTHER_CONTAINER },
  });
  await host.stop();
});
