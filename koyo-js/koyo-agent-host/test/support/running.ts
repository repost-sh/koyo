import { join } from "node:path";

import { run } from "../../src/daemon/daemon";
import { type Folder, folder } from "../../src/daemon/folder";
import { FakeProvider } from "../../src/providers/fake";
import { type Clients, overSocket } from "./rpc";
import type { Server } from "./server";

const KOYO = "/Applications/Koyo.app/Contents/MacOS/koyo";

/** The host's folder in `on`'s data folder. */
export function folderOf(on: Server): Folder {
  return folder(join(on.data, "agents"));
}

/** A host serving in a test. */
export class Running {
  readonly outcome: Promise<unknown>;
  /** The host's own socket, as Koyo's app reaches it. */
  readonly app: Clients;

  private constructor(outcome: Promise<unknown>, app: Clients) {
    this.outcome = outcome;
    this.app = app;
  }

  /** The host of `on`'s data folder, with the fake provider, once it said it's ready. */
  static async start(on: Server): Promise<Running> {
    const ready = Promise.withResolvers<undefined>();
    const outcome = run({
      root: folderOf(on).root,
      koyo: KOYO,
      foreground: true,
      service: false,
      followed: undefined,
      onHost: false,
      providers: [new FakeProvider()],
      places: on.places,
      ready: () => {
        ready.resolve(undefined);
      },
    });
    await ready.promise;
    return new Running(outcome, overSocket(folderOf(on).socket));
  }

  /** Asks the host to stop, and waits for it to. */
  async stop(): Promise<void> {
    await this.app.chats.shutdown({});
    await this.outcome;
  }
}
