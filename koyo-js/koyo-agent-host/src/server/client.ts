import type { Socket } from "bun";

import { log } from "../log";
import type { Method } from "../protocol/methods";
import { MAX_LINE_BYTES, PROTOCOL, RELEASE } from "../protocol/wire";
import { LineReader, type Lines } from "./lines";
import { Outbox } from "./outbox";

const encoder = new TextEncoder();

/** How much may wait for a client before it's cut off: a few of the largest lines. */
const MAX_WAITING = 4 * MAX_LINE_BYTES;

/** What a client on a container's socket may ask: a hello, then its CLI chats' reports. */
const REPORTING: ReadonlySet<Method> = new Set(["hello", "cli.report"]);
const ONLY_REPORTS = "A container's socket takes its CLI chats' reports alone.";

/**
 * Where the client's hello left it: not said yet, of this protocol, or of another, with what each
 * of its requests but `shutdown` is told.
 */
type Greeting = { readonly kind: "none" }
  | { readonly kind: "agreed" }
  | { readonly kind: "mismatch"; readonly refusal: string };

/**
 * What a client of `protocol`, from release `release`, is told by a host of another protocol: the
 * side that's behind, and the release it needs, the one of the side that's ahead.
 */
function mismatch(protocol: number, release: string): string {
  const behind = protocol < PROTOCOL
    ? `This client is behind this host, and needs Koyo ${RELEASE} or later`
    : `This host is behind this client, and needs Koyo ${release} or later`;
  return `${behind}; only \`shutdown\` is answered.`;
}

export class Client {
  /**
   * The container whose socket the client came in on, which it may only report the CLI chats of
   * that container's on; `null` for a client of the host's own socket.
   */
  readonly container: string | null;
  readonly #socket: Socket<Client>;
  readonly #reader = new LineReader(MAX_LINE_BYTES);
  readonly #outbox = new Outbox();
  #greeting: Greeting = { kind: "none" };
  /** Ends the connection once what waits has gone. */
  #ending = false;
  #closed = false;
  readonly #onClose: (() => void)[] = [];

  constructor(socket: Socket<Client>, container: string | null) {
    this.#socket = socket;
    this.container = container;
  }

  receive(chunk: Uint8Array): Lines {
    return this.#reader.push(chunk);
  }

  /** The client said hello, speaking `protocol`, from release `release`. */
  greet(protocol: number, release: string): void {
    this.#greeting = protocol === PROTOCOL
      ? { kind: "agreed" }
      : { kind: "mismatch", refusal: mismatch(protocol, release) };
  }

  /** Why `method` isn't answered for this client now, if it isn't. */
  refusal(method: Method): string | undefined {
    if (this.container !== null && !REPORTING.has(method)) {
      return ONLY_REPORTS;
    }
    if (method === "hello") {
      return undefined;
    }
    const greeting = this.#greeting;
    switch (greeting.kind) {
      case "none": {
        return "Say hello first.";
      }
      case "mismatch": {
        return method === "shutdown" ? undefined : greeting.refusal;
      }
      case "agreed": {
        return undefined;
      }
    }
  }

  /** Sends a line, after what waits. Nothing goes to a client that's closed or ending. */
  send(line: string): void {
    if (this.#closed || this.#ending) {
      return;
    }
    this.#outbox.push(encoder.encode(line), this.#socket);
    if (this.#outbox.waiting > MAX_WAITING) {
      log.warn("A client stopped reading; it's cut off.");
      this.#socket.terminate();
    }
  }

  /** Writes what waits, as much as the socket takes; it calls again when it takes more. */
  drain(): void {
    this.#outbox.drain(this.#socket);
    if (this.#ending && this.#outbox.waiting === 0) {
      this.#socket.end();
    }
  }

  /** Runs `action` once the client is gone, for what it subscribed to. */
  onClose(action: () => void): void {
    this.#onClose.push(action);
  }

  /** Ends the connection once what waits for it has gone. */
  end(): void {
    this.#ending = true;
    this.drain();
  }

  closed(): void {
    if (this.#closed) {
      return;
    }
    this.#closed = true;
    this.#outbox.clear();
    for (const action of this.#onClose.splice(0)) {
      action();
    }
  }
}
