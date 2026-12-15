import { join } from "node:path";

import { run } from "../../src/daemon/daemon";
import { type Folder, folder } from "../../src/daemon/folder";
import { FakeProvider } from "../../src/providers/fake";
import { LineClient } from "./line-client";
import { type Clients, overSocket } from "./rpc";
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

/** A host serving in a test, and the clients the test made of its doors. */
export class Running {
  readonly outcome: Promise<unknown>;
  /** The host's own socket, as Koyo's app reaches it. */
  readonly app: Clients;
  readonly #doors: LineClient[] = [];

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

  /** A client of the door at `path`, said hello. */
  async door(path: string): Promise<LineClient> {
    const client = await LineClient.connect(path);
    this.#doors.push(client);
    await client.hello();
    return client;
  }

  /** Asks the host to stop, and waits for it to. */
  async stop(): Promise<void> {
    await this.app.chats.shutdown({});
    await this.outcome;
    for (const client of this.#doors.splice(0)) {
      client.close();
    }
  }
}

/** What `client` is answered asking `method`, as request `id`. */
export async function asked(client: LineClient, id: number, method: string, params: unknown):
Promise<unknown> {
  client.request(id, method, params);
  const received = await client.next();
  return received.kind === "line" ? received.line : received;
}
