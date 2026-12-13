import { join } from "node:path";

import { run } from "../../src/daemon/daemon";
import { type Folder, folder } from "../../src/daemon/folder";
import { HANDSHAKE_LIMIT } from "../../src/pipes/window";
import { FakeProvider } from "../../src/providers/fake";
import { LineClient } from "./line-client";
import type { Server } from "./server";

const KOYO = "/Applications/Koyo.app/Contents/MacOS/koyo";

/** The host's folder in `on`'s data folder. */
export function folderOf(on: Server): Folder {
  return folder(join(on.data, "agents"));
}

/** The socket of container `name` on the host of `on`'s data folder. */
export function socketOf(on: Server, name: string): string {
  return join(folderOf(on).containers, `${name}.sock`);
}

/** A host serving in a test, and the clients the test made of it. */
export class Running {
  readonly outcome: Promise<unknown>;
  /** A client of the host's own socket, said hello. */
  readonly app: LineClient;
  readonly #clients: LineClient[];

  private constructor(outcome: Promise<unknown>, app: LineClient, clients: LineClient[]) {
    this.outcome = outcome;
    this.app = app;
    this.#clients = clients;
  }

  /**
   * The host of `on`'s data folder, with the fake provider, once it said it's ready: its window
   * pipes wait `handshake` ms for their app.
   */
  static async start(on: Server, handshake = HANDSHAKE_LIMIT): Promise<Running> {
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
      handshake,
      ready: () => {
        ready.resolve(undefined);
      },
    });
    await ready.promise;
    const clients: LineClient[] = [];
    const app = await connected(folderOf(on).socket, clients);
    return new Running(outcome, app, clients);
  }

  /** A client of the socket at `path`, said hello. */
  async client(path: string): Promise<LineClient> {
    return await connected(path, this.#clients);
  }

  /** Asks the host to stop, and waits for it to. */
  async stop(): Promise<void> {
    this.app.request(999, "shutdown", {});
    await this.outcome;
    for (const client of this.#clients.splice(0)) {
      client.close();
    }
  }
}

async function connected(path: string, clients: LineClient[]): Promise<LineClient> {
  const client = await LineClient.connect(path);
  clients.push(client);
  await client.hello();
  return client;
}

/** What `client` is answered asking `method`, as request `id`. */
export async function asked(client: LineClient, id: number, method: string, params: unknown):
Promise<unknown> {
  client.request(id, method, params);
  const received = await client.next();
  return received.kind === "line" ? received.line : received;
}
