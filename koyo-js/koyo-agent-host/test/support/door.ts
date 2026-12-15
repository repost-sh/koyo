import { z } from "zod";

import { RELEASE } from "../../src/protocol/build";
import { PROTOCOL } from "../../src/protocol/wire";
import { Peer } from "./peer";
import type { Running } from "./running";
import { checkout, type Server } from "./server";

const Greeted = z.object({ id: z.literal(0), result: z.object({ protocol: z.literal(PROTOCOL) }) });

/** A chat of the chat view, made in container `name`'s worktree, which opens its door. */
export async function chatIn(on: Server, host: Running, name: string): Promise<string> {
  const { thread } = await host.app.chats.createThread({
    cwd: checkout(on, name),
    provider: "fake",
  });
  if (thread === undefined) {
    throw new Error("No chat was made.");
  }
  return thread.id;
}

/** A client of the door at `path`, which said hello. */
export async function greeted(path: string): Promise<Peer> {
  const peer = await Peer.connect(path);
  peer.request(0, "hello", { client: { kind: "test" }, protocol: PROTOCOL, release: RELEASE });
  Greeted.parse(await peer.line());
  return peer;
}

/** `first` then `then`, as one piece. */
export function joined(first: Uint8Array, then: Uint8Array): Uint8Array {
  const both = new Uint8Array(first.length + then.length);
  both.set(first);
  both.set(then, first.length);
  return both;
}
