import { HostError } from "../../src/protocol/errors";
import type { Handlers } from "../../src/protocol/wire";
import type { Client } from "../../src/server/client";

function notHere(): never {
  throw new HostError("internal", "Not in this test.");
}

/** Takes what it's given and does nothing: what a test isn't about. */
export function ignore(): void {}

/** A door's handlers: those `given`, and every other refused as no part of the test. */
export function handlers(given: Partial<Handlers<Client>>): Handlers<Client> {
  return {
    "hello": notHere,
    "cli.report": notHere,
    "pipe.terminals": notHere,
    "pipe.window": notHere,
    ...given,
  };
}
