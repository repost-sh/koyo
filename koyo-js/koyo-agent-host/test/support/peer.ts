import type { Socket } from "bun";

import { Outbox } from "../../src/server/outbox";
import { socketAddress } from "../../src/socket";

const encoder = new TextEncoder();
const NEWLINE = 0x0A;

/** What a peer writes on and reads from: one end of a connection. */
interface Wire {
  readonly write: (bytes: Uint8Array) => number;
  readonly end: () => void;
  readonly pause: () => void;
  readonly resume: () => void;
}

/**
 * One end of a connection in a test, either side of a pipe: it keeps every byte it's sent, for
 * the test to take in order, as lines or as bytes, and writes what it's given as the socket
 * takes it.
 */
export class Peer {
  readonly #wire: Wire;
  readonly #outbox = new Outbox();
  #got = new Uint8Array(64 * 1024);
  #length = 0;
  /** How much of what came the test has taken. */
  #taken = 0;
  #closed = false;
  #offered = 0;
  readonly #waiting = new Set<() => void>();

  constructor(wire: Wire) {
    this.#wire = wire;
  }

  /** A peer connected to the socket at `path`. */
  static async connect(path: string): Promise<Peer> {
    const connected = await Bun.connect<Peer>({
      unix: socketAddress(path),
      socket: {
        open(socket) {
          socket.data = new Peer(wireOf(socket));
        },
        data(socket, chunk) {
          socket.data.received(chunk);
        },
        drain(socket) {
          socket.data.drain();
        },
        close(socket) {
          socket.data.closed();
        },
      },
    });
    return connected.data;
  }

  /** How many bytes of what it was given the socket took. */
  get written(): number {
    return this.#offered - this.#outbox.waiting;
  }

  /** Whether the other end hung up. */
  get isClosed(): boolean {
    return this.#closed;
  }

  write(bytes: Uint8Array | string): void {
    const given = typeof bytes === "string" ? encoder.encode(bytes) : bytes;
    this.#offered += given.length;
    this.#outbox.push(given, this.#wire);
  }

  request(id: number, method: string, params: unknown): void {
    this.write(`${JSON.stringify({ id, method, params })}\n`);
  }

  /** The next line that came, without its newline, read as JSON. */
  async line(): Promise<unknown> {
    await this.#until(() => this.#got.subarray(this.#taken, this.#length).includes(NEWLINE));
    const end = this.#got.indexOf(NEWLINE, this.#taken);
    if (end < 0 || end >= this.#length) {
      return "closed";
    }
    const line = new TextDecoder().decode(this.#got.subarray(this.#taken, end));
    this.#taken = end + 1;
    const parsed: unknown = JSON.parse(line);
    return parsed;
  }

  /** The next `count` bytes that came, once they have; fewer if it closed first. */
  async bytes(count: number): Promise<Uint8Array> {
    await this.#until(() => this.#length - this.#taken >= count);
    const end = Math.min(this.#taken + count, this.#length);
    const taken = this.#got.slice(this.#taken, end);
    this.#taken = end;
    return taken;
  }

  /** Waits for the other end to hang up. */
  async hungUp(): Promise<void> {
    await this.#until(() => false);
  }

  pause(): void {
    this.#wire.pause();
  }

  resume(): void {
    this.#wire.resume();
  }

  close(): void {
    this.#wire.end();
  }

  received(chunk: Uint8Array): void {
    if (this.#length + chunk.length > this.#got.length) {
      const grown = new Uint8Array(Math.max(this.#got.length * 2, this.#length + chunk.length));
      grown.set(this.#got.subarray(0, this.#length));
      this.#got = grown;
    }
    this.#got.set(chunk, this.#length);
    this.#length += chunk.length;
    this.#wake();
  }

  drain(): void {
    this.#outbox.drain(this.#wire);
    this.#wake();
  }

  closed(): void {
    this.#closed = true;
    this.#wake();
  }

  async #until(done: () => boolean): Promise<void> {
    while (!done() && !this.#closed) {
      const woken = Promise.withResolvers<undefined>();
      const wake = (): void => {
        woken.resolve(undefined);
      };
      this.#waiting.add(wake);
      await woken.promise;
      this.#waiting.delete(wake);
    }
  }

  #wake(): void {
    for (const wake of this.#waiting) {
      wake();
    }
  }
}

/** The wire of a socket of Bun's. */
export function wireOf<Data>(socket: Socket<Data>): Wire {
  return {
    write: (bytes) => socket.write(bytes),
    end: () => {
      socket.end();
    },
    pause: () => {
      socket.pause();
    },
    resume: () => {
      socket.resume();
    },
  };
}

/** A stand-in for a listener at `path`, each connection to it a peer, in the order they came. */
export class Listener {
  readonly peers: Peer[] = [];
  readonly #stop: () => void;
  readonly #came = new Set<() => void>();

  constructor(path: string) {
    const { peers } = this;
    const came = this.#came;
    const listener = Bun.listen<Peer>({
      unix: socketAddress(path),
      socket: {
        open(socket) {
          socket.data = new Peer(wireOf(socket));
          peers.push(socket.data);
          for (const wake of came) {
            wake();
          }
        },
        data(socket, chunk) {
          socket.data.received(chunk);
        },
        drain(socket) {
          socket.data.drain();
        },
        close(socket) {
          socket.data.closed();
        },
      },
    });
    this.#stop = () => {
      listener.stop(true);
    };
  }

  /** The `at`th connection that came, once it has. */
  async peer(at: number): Promise<Peer> {
    while (this.peers.length <= at) {
      const woken = Promise.withResolvers<undefined>();
      const wake = (): void => {
        woken.resolve(undefined);
      };
      this.#came.add(wake);
      await woken.promise;
      this.#came.delete(wake);
    }
    const peer = this.peers.at(at);
    if (peer === undefined) {
      throw new Error("no such connection");
    }
    return peer;
  }

  stop(): void {
    this.#stop();
  }
}
