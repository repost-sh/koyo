import { chmodSync, rmSync } from "node:fs";
import { createServer, type Http2Session } from "node:http2";

import { connectNodeAdapter } from "@connectrpc/connect-node";

import { socketAddress } from "../socket";
import type { Origin } from "./caller";
import type { Served } from "./calls";
import { routes } from "./router";
import { served as interceptor } from "./served";

/**
 * The largest message the host takes: a piece of a file, 4 MiB at most, with room to spare. A
 * larger one is refused, `RESOURCE_EXHAUSTED`.
 */
export const READ_MAX_BYTES = 8 * 1024 * 1024;

/**
 * How long a connection has to end once the host stops: what's under way answers, as the reply to
 * the call that stopped the host does, and is cut off past it.
 */
export const ENDS_WITHIN_MS = 2_000;

export interface RpcServer {
  /** How many connections are open. */
  readonly connections: () => number;
  /**
   * Stops listening, ends every connection once what's under way on it has answered, within
   * `ENDS_WITHIN_MS`, and takes the socket away. The streams end first, as the host stops
   * (`Served.stopping`).
   */
  readonly stop: () => Promise<void>;
}

/**
 * Serves the host's services on the socket at `path`, made this user's alone (0600), to clients
 * of `origin` (`served`): gRPC alone, over HTTP/2 with no TLS. The keepalive is the clients'.
 */
export async function serveRpc(path: string, origin: Origin, served: Served): Promise<RpcServer> {
  const handler = connectNodeAdapter({
    routes: routes(served),
    interceptors: [interceptor(origin, served.sessions)],
    grpc: true,
    connect: false,
    grpcWeb: false,
    readMaxBytes: READ_MAX_BYTES,
  });
  const connections = new Map<Http2Session, Connection>();
  const server = createServer(handler);
  server.on("session", (session) => {
    const connection = new Connection(session);
    connections.set(session, connection);
    session.once("close", () => {
      connections.delete(session);
      connection.closed();
    });
  });
  server.on("stream", (stream) => {
    const { session } = stream;
    const connection = session === undefined ? undefined : connections.get(session);
    connection?.opened();
    stream.once("close", () => {
      connection?.ended();
    });
  });
  rmSync(path, { force: true });
  const listening = Promise.withResolvers<undefined>();
  server.once("error", listening.reject);
  server.listen(socketAddress(path), () => {
    listening.resolve(undefined);
  });
  await listening.promise;
  chmodSync(path, 0o600);
  return {
    connections: () => connections.size,
    stop: async () => {
      server.close();
      rmSync(path, { force: true });
      await Promise.all([...connections.values()].map(async (connection) => {
        await connection.end();
      }));
    },
  };
}

/**
 * A connection the host serves, and the calls under way on it, which its end waits for: it ends
 * once they have, or past `ENDS_WITHIN_MS`.
 */
class Connection {
  readonly #session: Http2Session;
  readonly #over = Promise.withResolvers<undefined>();
  #streams = 0;
  #ending = false;

  constructor(session: Http2Session) {
    this.#session = session;
  }

  /** A call started on it. */
  opened(): void {
    this.#streams += 1;
  }

  /** A call on it ended. */
  ended(): void {
    this.#streams -= 1;
    this.#endIfIdle();
  }

  /** It closed, from either end. */
  closed(): void {
    this.#over.resolve(undefined);
  }

  /** Takes no new call, and ends once the calls under way have. */
  async end(): Promise<void> {
    this.#ending = true;
    this.#session.close();
    const late = setTimeout(() => {
      this.#session.destroy();
    }, ENDS_WITHIN_MS);
    this.#endIfIdle();
    await this.#over.promise;
    clearTimeout(late);
  }

  #endIfIdle(): void {
    if (this.#ending && this.#streams === 0) {
      this.#session.destroy();
    }
  }
}
