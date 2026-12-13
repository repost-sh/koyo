import type { Socket } from "bun";

import { log } from "../log";
import type { End, Heard } from "../pipes/pipe";
import type { ClientKind, Method } from "../protocol/methods";
import { MAX_LINE_BYTES, PROTOCOL, RELEASE } from "../protocol/wire";
import { LineReader } from "./lines";
import { Outbox } from "./outbox";

const encoder = new TextEncoder();

/** How much may wait for a client before it's cut off: a few of the largest lines. */
const MAX_WAITING = 4 * MAX_LINE_BYTES;

/**
 * What a client on a container's socket may ask: a hello, then its CLI chats' reports and pipes
 * for its chats.
 */
const CONTAINERS: ReadonlySet<Method> = new Set([
  "hello",
  "cli.report",
  "pipe.terminals",
  "pipe.window",
]);
const CONTAINERS_ONLY = "A container's socket takes its CLI chats' reports and its chats' pipes "
  + "alone.";

/** What only Koyo's app on a Mac asks: which chats its windows show, and their window pipes. */
const APPS: ReadonlySet<Method> = new Set(["cli.open", "cli.close", "pipe.serve", "pipe.refuse"]);
const APPS_ONLY = "Only Koyo's app on a Mac says which chats its windows show, and serves their "
  + "window pipes.";

/**
 * Where the client's hello left it: not said yet, of this protocol, or of another, with what each
 * of its requests but `shutdown` is told.
 */
type Greeting = { readonly kind: "none" }
  | { readonly kind: "agreed" }
  | { readonly kind: "mismatch"; readonly refusal: string };

/**
 * What the client's bytes are read as: lines, each a request; held, unread, while a pipe it asked
 * for is made; or a pipe's, told to the pipe.
 */
type Reading = { readonly kind: "lines" }
  | { readonly kind: "held"; readonly held: Uint8Array[] }
  | { readonly kind: "piped"; readonly pipe: Heard };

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
  #kind: ClientKind | null = null;
  #reading: Reading = { kind: "lines" };
  /** What runs once the client is told the answer to the request that held it. */
  readonly #onAnswered: (() => void)[] = [];
  /** Ends the connection once what waits has gone. */
  #ending = false;
  #closed = false;
  readonly #onClose: (() => void)[] = [];

  constructor(socket: Socket<Client>, container: string | null) {
    this.#socket = socket;
    this.container = container;
  }

  /** What the client said it is in its hello; `null` before it said hello. */
  get kind(): ClientKind | null {
    return this.#kind;
  }

  /** Whether the client is held for a pipe, its bytes unread (`hold`). */
  get held(): boolean {
    return this.#reading.kind === "held";
  }

  /**
   * Reads `chunk`: each line it ends is a request, which `answer` answers, until one makes the
   * client a pipe's, which its bytes are from then on. `false` when a line grew past the bound.
   */
  receive(chunk: Uint8Array, answer: (line: string) => void): boolean {
    const reading = this.#reading;
    switch (reading.kind) {
      case "held": {
        if (chunk.length > 0) {
          reading.held.push(chunk.slice());
        }
        return true;
      }
      case "piped": {
        reading.pipe.sent(chunk);
        return true;
      }
      case "lines": {
        const read = this.#reader.read(chunk, (line) => {
          answer(line);
          return this.#reading.kind === "lines";
        });
        return read === "stopped" ? this.receive(this.#reader.rest(), answer) : read === "read";
      }
    }
  }

  /**
   * Reads no more requests of the client, for a pipe it asked for: what it sends from now on
   * waits, unread, for the pipe to be made (`join`).
   */
  hold(): void {
    this.#reading = { kind: "held", held: [] };
    this.#socket.pause();
  }

  /**
   * Runs `action` once the client is told the answer to the request that held it (`answered`):
   * a pipe whose other end writes to it as it's joined waits for that.
   */
  onAnswered(action: () => void): void {
    this.#onAnswered.push(action);
  }

  /** The client was told the answer to the request that held it, as the server sent it. */
  answered(): void {
    for (const action of this.#onAnswered.splice(0)) {
      action();
    }
  }

  /** The client as an end of a pipe: what's written to it waits for it with no bound of its own. */
  asEnd(): End {
    return {
      write: (bytes) => {
        if (!this.#closed) {
          this.#outbox.push(bytes, this.#socket);
        }
      },
      waiting: () => this.#outbox.waiting,
      pause: () => {
        this.#socket.pause();
      },
      resume: () => {
        this.#socket.resume();
      },
      end: () => {
        this.end();
      },
    };
  }

  /**
   * Tells the held client's bytes to the pipe that hears it as `pipe`, what it sent meanwhile
   * first; a client that went ends the pipe at once.
   */
  join(pipe: Heard): void {
    const held = this.#reading.kind === "held" ? this.#reading.held : [];
    this.#reading = { kind: "piped", pipe };
    this.#socket.resume();
    for (const bytes of held) {
      pipe.sent(bytes);
    }
    if (this.#closed) {
      pipe.closed();
    }
  }

  /** The client said hello as a client of kind `kind`, speaking `protocol`, from `release`. */
  greet(kind: ClientKind, protocol: number, release: string): void {
    this.#kind = kind;
    this.#greeting = protocol === PROTOCOL
      ? { kind: "agreed" }
      : { kind: "mismatch", refusal: mismatch(protocol, release) };
  }

  /** Why `method` isn't answered for this client now, if it isn't. */
  refusal(method: Method): string | undefined {
    if (this.container !== null && !CONTAINERS.has(method)) {
      return CONTAINERS_ONLY;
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
        return APPS.has(method) && this.#kind !== "app" ? APPS_ONLY : undefined;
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
    if (this.#reading.kind === "piped") {
      this.#reading.pipe.drained();
    }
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
    if (this.#reading.kind === "piped") {
      this.#reading.pipe.closed();
    }
    for (const action of this.#onClose.splice(0)) {
      action();
    }
  }
}
