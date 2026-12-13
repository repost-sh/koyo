import { Outbox } from "../server/outbox";

/** One end of a pipe: a connection the host reads, and writes through what waits for it. */
export interface End {
  /** Writes `bytes` after what waits for the end, as much as it takes now. */
  readonly write: (bytes: Uint8Array) => void;
  /** How many bytes wait for the end. */
  readonly waiting: () => number;
  /** Stops reading the end, until `resume`. */
  readonly pause: () => void;
  readonly resume: () => void;
  /** Ends the end once what waits for it has gone. */
  readonly end: () => void;
}

/** What an end tells the pipe it's an end of. */
export interface Heard {
  /** It sent `bytes`. */
  readonly sent: (bytes: Uint8Array) => void;
  /** It took what waited for it. */
  readonly drained: () => void;
  /** It went. */
  readonly closed: () => void;
}

/**
 * Two ends joined: what each sends is written to the other, and while the other hasn't taken it
 * all the end isn't read, so a reader that stops reading holds its writer back, and what waits
 * never grows past a piece read (backpressure). Either end going ends the other, once what waits
 * for it has gone.
 */
export class Pipe {
  readonly #ends: readonly [End, End];
  readonly #onEnd: () => void;
  #ended = false;

  /** Joins `a` and `b`; `onEnd` runs once, as the pipe ends. */
  constructor(a: End, b: End, onEnd: () => void) {
    this.#ends = [a, b];
    this.#onEnd = onEnd;
  }

  /** What end `at` (0 or 1) tells the pipe. */
  heard(at: 0 | 1): Heard {
    const [from, to] = at === 0 ? this.#ends : [this.#ends[1], this.#ends[0]];
    return {
      sent: (bytes) => {
        to.write(bytes.slice());
        if (to.waiting() > 0) {
          from.pause();
        }
      },
      drained: () => {
        if (from.waiting() === 0) {
          to.resume();
        }
      },
      closed: () => {
        this.end();
      },
    };
  }

  /** Ends both ends, each once what waits for it has gone. */
  end(): void {
    if (this.#ended) {
      return;
    }
    this.#ended = true;
    for (const end of this.#ends) {
      end.end();
    }
    this.#onEnd();
  }
}

/** A connection of Bun's as an end: written through an outbox of its own. */
export interface Connection {
  readonly write: (bytes: Uint8Array) => number;
  readonly pause: () => void;
  readonly resume: () => void;
  readonly end: () => void;
}

/** `connection` as an end of a pipe, with what waits for it. */
export class ConnectionEnd implements End {
  readonly #connection: Connection;
  readonly #outbox = new Outbox();
  #ending = false;

  constructor(connection: Connection) {
    this.#connection = connection;
  }

  readonly write = (bytes: Uint8Array): void => {
    if (!this.#ending) {
      this.#outbox.push(bytes, this.#connection);
    }
  };

  readonly waiting = (): number => this.#outbox.waiting;

  readonly pause = (): void => {
    this.#connection.pause();
  };

  readonly resume = (): void => {
    this.#connection.resume();
  };

  readonly end = (): void => {
    this.#ending = true;
    this.drain();
  };

  /** Writes what waits, as much as the connection takes; it calls again when it takes more. */
  drain(): void {
    this.#outbox.drain(this.#connection);
    if (this.#ending && this.#outbox.waiting === 0) {
      this.#connection.end();
    }
  }
}
