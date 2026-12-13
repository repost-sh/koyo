import type { Handlers } from "../../src/protocol/wire";
import { HostError } from "../../src/protocol/wire";
import type { Client } from "../../src/server/client";

function notHere(): never {
  throw new HostError("internal", "Not in this test.");
}

/** Takes what it's given and does nothing: what a test isn't about. */
export function ignore(): void {}

export function handlers(given: Partial<Handlers<Client>>): Handlers<Client> {
  return {
    "hello": notHere,
    "shutdown": notHere,
    "preferences.set": notHere,
    "machine.reload": notHere,
    "providers.status": notHere,
    "catalog": notHere,
    "threads.watch": notHere,
    "threads.create": notHere,
    "threads.open": notHere,
    "threads.history": notHere,
    "threads.close": notHere,
    "threads.update": notHere,
    "threads.tab": notHere,
    "threads.read": notHere,
    "threads.delete": notHere,
    "turns.send": notHere,
    "turns.stop": notHere,
    "turns.compact": notHere,
    "queue.remove": notHere,
    "queue.edit": notHere,
    "queue.sendNow": notHere,
    "queue.resume": notHere,
    "threads.filesBack": notHere,
    "threads.rewind": notHere,
    "requests.respond": notHere,
    "attachments.write": notHere,
    "attachments.read": notHere,
    "cli.launch": notHere,
    "cli.report": notHere,
    "cli.ask": notHere,
    "cli.setup": notHere,
    "cli.forget": notHere,
    "move.hold": notHere,
    "move.release": notHere,
    "move.chats": notHere,
    "move.handOver": notHere,
    "move.takeIn": notHere,
    "move.forget": notHere,
    "pipe.terminals": notHere,
    "pipe.window": notHere,
    "pipe.serve": notHere,
    "pipe.refuse": notHere,
    "cli.open": notHere,
    "cli.close": notHere,
    ...given,
  };
}
