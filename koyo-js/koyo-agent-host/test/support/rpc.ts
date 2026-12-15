import { connect as connected } from "node:net";

import {
  type Client,
  type Code,
  ConnectError,
  createClient,
  createRouterTransport,
  type Transport,
} from "@connectrpc/connect";
import { createGrpcTransport } from "@connectrpc/connect-node";

import { Health } from "../../src/gen/grpc/health/v1/health_pb";
import { ChatService, ClientKind } from "../../src/gen/koyo/chat/v1/chat_pb";
import { CliChatService } from "../../src/gen/koyo/chat/v1/cli_pb";
import { MoveService } from "../../src/gen/koyo/chat/v1/moves_pb";
import { FailureSchema } from "../../src/gen/koyo/chat/v1/records_pb";
import type { Origin } from "../../src/rpc/caller";
import type { Served } from "../../src/rpc/calls";
import { routes } from "../../src/rpc/router";
import { served as interceptor } from "../../src/rpc/served";
import { READ_MAX_BYTES } from "../../src/rpc/server";
import { SESSION_HEADER } from "../../src/rpc/sessions";
import { socketAddress } from "../../src/socket";

/** A client of each of the host's services, over one transport. */
export interface Clients {
  readonly chats: Client<typeof ChatService>;
  readonly cli: Client<typeof CliChatService>;
  readonly moves: Client<typeof MoveService>;
  readonly health: Client<typeof Health>;
}

export function clientsOver(transport: Transport): Clients {
  return {
    chats: createClient(ChatService, transport),
    cli: createClient(CliChatService, transport),
    moves: createClient(MoveService, transport),
    health: createClient(Health, transport),
  };
}

/** The host `served` serves, in this process, as the socket of `origin` serves it. */
export function inProcess(served: Served, origin: Origin = "here"): Clients {
  return clientsOver(createRouterTransport(routes(served), {
    router: {
      interceptors: [interceptor(origin, served.sessions)],
      readMaxBytes: READ_MAX_BYTES,
    },
  }));
}

/** The host serving the socket at `path`, reached over it. */
export function overSocket(path: string): Clients {
  return clientsOver(createGrpcTransport({
    baseUrl: "http://koyo.invalid",
    nodeOptions: { createConnection: () => connected(socketAddress(path)) },
  }));
}

/** A session a test keeps with a host: its id, as calls name it, until it lets go. */
export interface Kept {
  readonly id: string;
  /** What a call names it with. */
  readonly header: Record<string, string>;
  readonly close: () => void;
}

/** Opens a session of a client of `kind` with the host `clients` reach, once it's welcomed. */
export async function session(
  clients: Clients,
  kind: ClientKind = ClientKind.TEST,
): Promise<Kept> {
  const ending = new AbortController();
  const stream = clients.chats.openSession({ kind, release: "0.1.0" }, { signal: ending.signal });
  const iterator = stream[Symbol.asyncIterator]();
  const first = await iterator.next();
  if (first.done === true || first.value.kind.case !== "welcome") {
    throw new Error("The host didn't welcome the session.");
  }
  const id = first.value.kind.value.session;
  return {
    id,
    header: { [SESSION_HEADER]: id },
    close: () => {
      ending.abort();
    },
  };
}

/** How the call `asked` was refused: its code, and its `Failure`'s code if it says one. */
export async function refusedWith(asked: Promise<unknown>): Promise<[Code, number | undefined]> {
  try {
    await asked;
  } catch (error) {
    const refused = ConnectError.from(error);
    return [refused.code, refused.findDetails(FailureSchema).at(0)?.code];
  }
  throw new Error("The call was answered.");
}

/** The next message of `stream`, which must send one. */
export async function next<T>(stream: AsyncIterator<T>): Promise<T> {
  const read = await stream.next();
  if (read.done === true) {
    throw new Error("The stream ended.");
  }
  return read.value;
}

/** `messages`, as a client's stream sends them, in order. */
export async function* sent<T>(...messages: T[]): AsyncIterable<T> {
  for (const message of messages) {
    yield await Promise.resolve(message);
  }
}
