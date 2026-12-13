import { chmodSync } from "node:fs";

import { log } from "../log";
import type { Method } from "../protocol/methods";
import {
  errorLine,
  handle,
  type Handlers,
  HostError,
  MAX_LINE_BYTES,
  readLine,
  resultLine,
} from "../protocol/wire";
import { socketAddress } from "../socket";
import { Client } from "./client";

export interface Server {
  /** How many clients are connected. */
  readonly clients: () => number;
  /** Stops listening, and hangs up on every client once what it's owed has gone. */
  readonly stop: () => void;
}

/** Listens at `path`, for this user only, answering with `handlers`. */
export function serve(path: string, handlers: Handlers<Client>): Server {
  return listen(path, handlers, null);
}

/**
 * Listens at `path`, for this user only, for the processes of container `container`, which the
 * container's proxy device of Incus's reaches (docs/cloud.md 5): `handlers` answer its clients'
 * hellos, the reports of its CLI chats and the pipes of its chats alone (`Client.refusal`,
 * `Containers`).
 */
export function serveContainer(
  path: string,
  handlers: Handlers<Client>,
  container: string,
): Server {
  return listen(path, handlers, container);
}

/**
 * Listens at `path`, for this user only, answering with `handlers`, for clients of `container`'s
 * socket, or of the host's own for `null`.
 */
function listen(path: string, handlers: Handlers<Client>, container: string | null): Server {
  const clients = new Set<Client>();
  const listener = Bun.listen<Client>({
    unix: socketAddress(path),
    socket: {
      open(socket) {
        socket.data = new Client(socket, container);
        clients.add(socket.data);
      },
      data(socket, chunk) {
        const client = socket.data;
        const whole = client.receive(chunk, (line) => {
          answer(handlers, client, line);
        });
        if (!whole) {
          const message = `A line is over ${String(MAX_LINE_BYTES)} bytes.`;
          client.send(errorLine(null, { code: "bad_request", message }));
          client.end();
        }
      },
      drain(socket) {
        socket.data.drain();
      },
      close(socket) {
        clients.delete(socket.data);
        socket.data.closed();
      },
      error(socket, error) {
        log.warn("A client's connection failed", error);
        clients.delete(socket.data);
        socket.data.closed();
      },
    },
  });
  chmodSync(path, 0o600);
  return {
    clients: () => clients.size,
    stop: () => {
      listener.stop(false);
      for (const client of clients) {
        client.end();
      }
    },
  };
}

function answer(handlers: Handlers<Client>, client: Client, line: string): void {
  const request = readLine(line);
  if (request.kind === "invalid") {
    client.send(errorLine(request.id, request.error));
    return;
  }
  const { id, method } = request;
  const refusal = client.refusal(method);
  if (refusal !== undefined) {
    client.send(errorLine(id, { code: "not_allowed", message: refusal }));
    return;
  }
  const refuse = (error: unknown): void => {
    client.send(errorLine(id, failure(method, error)));
    if (error instanceof HostError && error.last) {
      client.end();
    }
  };
  const reply = (result: unknown): void => {
    client.send(resultLine(id, result));
  };
  try {
    const result = handle(handlers, method, request.params, client);
    if (result instanceof Promise) {
      result.then(reply, refuse);
    } else {
      reply(result);
    }
  } catch (error) {
    refuse(error);
  }
}

function failure(method: Method, error: unknown): { code: HostError["code"]; message: string } {
  if (error instanceof HostError) {
    return { code: error.code, message: error.message };
  }
  log.error(`${method} failed`, error);
  return { code: "internal", message: "The host failed; its log says why." };
}
