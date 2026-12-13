import { randomUUID } from "node:crypto";

import type { WireError } from "../protocol/errors";
import { pipeKey, type WindowParams } from "../protocol/pipes";
import { eventLine, HostError } from "../protocol/wire";
import type { Client } from "../server/client";
import { Pipe } from "./pipe";
import { Showing } from "./showing";

/**
 * How long a window pipe waits for the app it's asked of to serve it or refuse it, in
 * milliseconds: the terminal wire's `HANDSHAKE_LIMIT` (`koyo-term-wire/src/protocol/hello.rs`).
 */
export const HANDSHAKE_LIMIT = 30_000;

const NO_WINDOW = "No Mac with this chat open is connected to this server: Koyo's window tools "
  + "act in a window that shows the chat. Its terminal tools work without one.";
const LATE = "The Mac whose window shows this chat didn't answer in time; try again.";
const CHANGED = "The window that acts for this chat changed before it answered; try again.";

/** A window pipe no app serves, saying `message`: asking again may go otherwise. */
function noApp(message: string): HostError {
  return new HostError("app_not_running", message, { retryable: true, last: true });
}

/**
 * Where a window pipe stands: waiting for its app; served, its two ends being told their
 * answers; joined; or ended.
 */
type Stand = { readonly kind: "waiting" }
  | { readonly kind: "served"; readonly app: Client }
  | { readonly kind: "joined"; readonly pipe: Pipe }
  | { readonly kind: "ended" };

interface WindowPipeOptions {
  /** The client of the container's socket that asked, held until the pipe is made. */
  readonly client: Client;
  /** How long its app has to serve it or refuse it. */
  readonly limit: number;
  /** Runs once, as the pipe is joined, or ends unjoined: the chat's next pipe may be asked. */
  readonly settled: () => void;
  /** Runs once, as the pipe ends, or isn't made. */
  readonly ended: () => void;
}

/**
 * A window pipe of a chat: the container's process that asked for it, held, waits for the app of
 * the window that acts for the chat to dial back and serve it. Once each of the two is told its
 * answer, they're joined, the bytes each sent past its request going first. One its app
 * refuses, or that waits past its limit, is refused, and ends the container's connection.
 */
class WindowPipe {
  /** Settles once the pipe is served, or refused: what the container's process is answered. */
  readonly made: Promise<void>;
  readonly #options: WindowPipeOptions;
  readonly #made = Promise.withResolvers<undefined>();
  /** Refuses the pipe once its app has had its time. */
  readonly #limit: Timer;
  #stand: Stand = { kind: "waiting" };
  /** How many of the two ends aren't told their answers yet. */
  #untold = 2;

  constructor(options: WindowPipeOptions) {
    this.#options = options;
    this.made = this.#made.promise;
    this.#limit = setTimeout(() => {
      this.refuse(noApp(LATE));
    }, options.limit);
    options.client.onAnswered(() => {
      this.#told();
    });
  }

  /** Serves the waiting pipe by `app`, the connection its app dialed back on, held from now on. */
  serve(app: Client): void {
    clearTimeout(this.#limit);
    app.hold();
    app.onAnswered(() => {
      this.#told();
    });
    this.#stand = { kind: "served", app };
    this.#made.resolve(undefined);
  }

  /** Refuses the waiting pipe with `error`, which the container's process is told. */
  refuse(error: HostError): void {
    clearTimeout(this.#limit);
    this.#stand = { kind: "ended" };
    this.#options.settled();
    this.#options.ended();
    this.#made.reject(error);
  }

  /**
   * Ends the pipe as the window that acts for its chat changes, or a newer pipe for the chat is
   * asked: a joined or served one at both its ends, a waiting one refused.
   */
  end(): void {
    const stand = this.#stand;
    switch (stand.kind) {
      case "waiting": {
        this.refuse(noApp(CHANGED));
        break;
      }
      case "served": {
        this.#stand = { kind: "ended" };
        this.#options.client.end();
        stand.app.end();
        this.#options.settled();
        this.#options.ended();
        break;
      }
      case "joined": {
        stand.pipe.end();
        break;
      }
      case "ended": {
        break;
      }
    }
  }

  /** One end was told its answer: once both are, a served pipe joins them. */
  #told(): void {
    this.#untold -= 1;
    const stand = this.#stand;
    if (this.#untold > 0 || stand.kind !== "served") {
      return;
    }
    const { client, ended, settled } = this.#options;
    const pipe = new Pipe(client.asEnd(), stand.app.asEnd(), () => {
      this.#stand = { kind: "ended" };
      ended();
    });
    this.#stand = { kind: "joined", pipe };
    client.join(pipe.heard(0));
    stand.app.join(pipe.heard(1));
    settled();
  }
}

/**
 * The window pipes of the chats: each joins a process of a chat's container to the app of the
 * window that acts for the chat (`Showing`), which the host asks for it (`pipe.wanted`) and
 * which dials back to serve it (`pipe.serve`), or refuses it (`pipe.refuse`). A chat's pipes are
 * asked one at a time: one waits for the one before to be joined, or not made, then ends it.
 * As the window that acts for a chat changes, its pipe ends.
 */
export class Windows {
  /** Which app windows show each chat, and which acts for it. */
  readonly showing: Showing;
  readonly #limit: number;
  /** Each chat's pipe asked of its window, by `pipeKey`, until it ends. */
  readonly #pipes = new Map<string, WindowPipe>();
  /** What each chat's next pipe waits for, by `pipeKey`: the last one asked settling. */
  readonly #turns = new Map<string, Promise<undefined>>();
  /** The pipes that wait for their app, by their id. */
  readonly #waiting = new Map<string, WindowPipe>();

  /** Window pipes that wait `limit` ms for their app. */
  constructor(limit: number) {
    this.#limit = limit;
    this.showing = new Showing((chat) => {
      this.#pipes.get(chat)?.end();
    });
  }

  /**
   * Makes `client`, of the container whose worktree is `worktree`, a window pipe of the chat
   * `asked` names, once the chat's pipe before has settled, ending that one: the window that
   * acts for the chat is asked for it, and it's made once its app serves it. Refused when no
   * window acts for the chat, and as its app refuses it, or doesn't answer in time.
   */
  async ask(asked: WindowParams, worktree: string, client: Client): Promise<void> {
    client.hold();
    const key = pipeKey(asked);
    const before = this.#turns.get(key);
    const turn = Promise.withResolvers<undefined>();
    this.#turns.set(key, turn.promise);
    const settled = (): void => {
      turn.resolve(undefined);
      if (this.#turns.get(key) === turn.promise) {
        this.#turns.delete(key);
      }
    };
    await before;
    this.#pipes.get(key)?.end();
    const window = this.showing.acting(asked);
    if (window === undefined) {
      settled();
      throw noApp(NO_WINDOW);
    }
    const id = randomUUID();
    const pipe = new WindowPipe({
      client,
      limit: this.#limit,
      settled,
      ended: () => {
        this.#waiting.delete(id);
        if (this.#pipes.get(key) === pipe) {
          this.#pipes.delete(key);
        }
      },
    });
    this.#pipes.set(key, pipe);
    this.#waiting.set(id, pipe);
    window.send(eventLine("pipe.wanted", { pipe: id, worktree, ...asked }));
    await pipe.made;
  }

  /** Serves the window pipe `id` by `app`, the connection its app dialed back on. */
  serve(id: string, app: Client): void {
    this.#waited(id).serve(app);
  }

  /** Refuses the window pipe `id`: its container's process is told `error`. */
  refuse(id: string, error: WireError): void {
    const refusal = { retryable: error.retryable === true, last: true };
    this.#waited(id).refuse(new HostError(error.code, error.message, refusal));
  }

  /** The pipe `id`, which waits for its app no more from now on. */
  #waited(id: string): WindowPipe {
    const pipe = this.#waiting.get(id);
    if (pipe === undefined) {
      throw new HostError("not_found", `No pipe ${id} waits to be served.`);
    }
    this.#waiting.delete(id);
    return pipe;
  }
}
