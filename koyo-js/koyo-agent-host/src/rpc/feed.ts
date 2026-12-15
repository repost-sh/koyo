import { Code, ConnectError } from "@connectrpc/connect";

import { Queue } from "../queue";

/**
 * How many messages may wait for a stream's client before it's cut off: one that stopped reading
 * would else hold the host's memory without end.
 */
export const MOST_WAITING = 10_000;

/**
 * What a stream sends, as it comes: given from wherever the host tells it, and read by the
 * stream's handler in order. It ends as its call ends (`signal`), so a handler waiting on it is
 * let go then; and with `RESOURCE_EXHAUSTED` once more than `MOST_WAITING` wait.
 */
export class Feed<T extends object> implements AsyncIterable<T> {
  readonly #queue = new Queue<T>();

  constructor(signal: AbortSignal) {
    if (signal.aborted) {
      this.#queue.end();
    }
    signal.addEventListener("abort", () => {
      this.#queue.end();
    }, { once: true });
  }

  /** Gives `value` to be sent, after what waits. */
  push(value: T): void {
    if (this.#queue.waiting >= MOST_WAITING) {
      const cutOff = "The client stopped reading; it's cut off.";
      this.end(new ConnectError(cutOff, Code.ResourceExhausted));
      return;
    }
    this.#queue.push(value);
  }

  /** Ends the stream once what waits has gone, as having failed with `failure` if one is given. */
  end(failure?: Error): void {
    this.#queue.end(failure);
  }

  [Symbol.asyncIterator](): AsyncIterator<T, undefined> {
    return this.#queue[Symbol.asyncIterator]();
  }
}

/** Comes once `signal` aborts: as the call's client lets go, its deadline passes or it stops. */
export async function ended(signal: AbortSignal): Promise<void> {
  if (signal.aborted) {
    return;
  }
  const aborted = Promise.withResolvers<undefined>();
  signal.addEventListener("abort", () => {
    aborted.resolve(undefined);
  }, { once: true });
  await aborted.promise;
}
