import { randomUUID } from "node:crypto";

import { Code, ConnectError } from "@connectrpc/connect";

import type { ClientKind } from "../protocol/methods";
import { type Caller, sameCaller } from "./caller";

/** The metadata a call names its session in (`OpenSession`'s `Welcome`). */
export const SESSION_HEADER = "koyo-session";

/**
 * A session a client keeps with the host (`OpenSession`), for as long as it keeps the session's
 * stream: who it is, and who it's from. A session of Koyo's app's is a window, which shows chats
 * and acts on them (`Showing`).
 */
export class Session {
  readonly id: string = randomUUID();
  readonly kind: ClientKind;
  readonly caller: Caller;
  /**
   * How many changes the session's follows of the chats (`FollowThreads`) were sent: an answer
   * that changes what they show says how many were sent before it, so the client knows once it
   * has them all.
   */
  told = 0;
  readonly #ending: (() => void)[] = [];

  constructor(kind: ClientKind, caller: Caller) {
    this.kind = kind;
    this.caller = caller;
  }

  /** Runs `action` once the session ends. */
  onEnd(action: () => void): void {
    this.#ending.push(action);
  }

  /** The session ended: what it holds goes. */
  end(): void {
    for (const action of this.#ending.splice(0)) {
      action();
    }
  }
}

/** The sessions open, by their ids. */
export class Sessions {
  readonly #open = new Map<string, Session>();

  /** A session of a client of `kind`, from `caller`, open until `close`. */
  open(kind: ClientKind, caller: Caller): Session {
    const session = new Session(kind, caller);
    this.#open.set(session.id, session);
    return session;
  }

  /** Ends `session`. */
  close(session: Session): void {
    if (this.#open.delete(session.id)) {
      session.end();
    }
  }

  /**
   * The session a call with `headers` names, if it names one; refused, `FAILED_PRECONDITION`,
   * when it names one that ended, or another caller's.
   */
  named(headers: Headers, caller: Caller): Session | undefined {
    const id = headers.get(SESSION_HEADER);
    if (id === null) {
      return undefined;
    }
    const session = this.#open.get(id);
    if (session === undefined || !sameCaller(session.caller, caller)) {
      throw new ConnectError(`Session ${id} isn't open.`, Code.FailedPrecondition);
    }
    return session;
  }

  /** How many sessions are open but `session`. */
  others(session: Session | undefined): number {
    return this.#open.size - (session === undefined ? 0 : 1);
  }

  /** Ends every session. */
  closeAll(): void {
    for (const session of this.#open.values()) {
      this.close(session);
    }
  }
}
