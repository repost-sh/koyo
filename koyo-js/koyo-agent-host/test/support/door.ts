import { z } from "zod";

import type { ClientKind } from "../../src/protocol/methods";
import { PROTOCOL, RELEASE } from "../../src/protocol/wire";
import { Peer } from "./peer";
import { asked, type Running } from "./running";
import { checkout, type Server } from "./server";

const Created = z.object({ result: z.object({ id: z.string() }) });
const Greeted = z.object({ id: z.literal(0), result: z.object({ protocol: z.literal(PROTOCOL) }) });

/** A chat of the chat view, made in container `name`'s worktree, which opens its door. */
export async function chatIn(on: Server, host: Running, name: string): Promise<string> {
  const params = {
    cwd: checkout(on, name),
    provider: "fake",
    model: null,
    effort: null,
    fast: false,
    permission: null,
    plan: false,
    brief: null,
  };
  return Created.parse(await asked(host.app, 1, "threads.create", params)).result.id;
}

/** A client of the socket at `path`, which said hello as a client of kind `kind`. */
export async function greeted(path: string, kind: ClientKind): Promise<Peer> {
  const peer = await Peer.connect(path);
  peer.request(0, "hello", { client: { kind }, protocol: PROTOCOL, release: RELEASE });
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
