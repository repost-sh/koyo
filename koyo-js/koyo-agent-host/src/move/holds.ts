import type { ThreadId } from "../protocol/ids";
import { eventLine, HostError } from "../protocol/wire";
import type { Store } from "../store/store";

/** Why nothing starts a turn of a chat whose worktree a move holds. */
function moving(): HostError {
  return new HostError("conflict", "This chat's worktree is moving: no turn starts until it ends.");
}

/** A client that waits for a hold of a worktree's chats, which is told what the hold waits for. */
export interface Holder {
  readonly send: (line: string) => void;
}

/** A client waiting for a hold to be taken, and its answer. */
interface Waiter {
  readonly holder: Holder;
  /** Answers it: true as the hold is taken, false when its move releases it first. */
  readonly answer: (held: boolean) => void;
}

interface Hold {
  /** The move it's for, whose it is. */
  readonly move: string;
  /** Whether it's taken: no turn of the folder's chats starts. */
  held: boolean;
  /** The chats it waits for, as its waiters were last told. */
  waiting: ThreadId[];
  /** The clients waiting for it to be taken. */
  waiters: Waiter[];
}

export interface HoldsOptions {
  /**
   * The chats of folder `cwd` at work, waiting on their person or running a task in the
   * background, in the order of their ids.
   */
  readonly busy: (cwd: string) => ThreadId[];
  /** The chats of folder `cwd` are held from now on, or no longer: `line` says so. */
  readonly held: (line: string) => void;
  /** Where the holds are kept, so that they outlast the host. */
  readonly store: Pick<Store, "moveHolds" | "keepMoveHold" | "dropMoveHold">;
}

/**
 * The holds of worktrees' chats for a move (docs/hosts.md 4.3, steps 1 and 2), each by the
 * checkout's folder, as threads name their `cwd`, and each the move's that asked for it, by the
 * move's id: kept in the store, so that it outlasts the client that asked and the host itself,
 * and ended only by its move's release or by the chats being forgotten. A client that asks again
 * for the same move waits for the same hold, and is told what it waits for.
 */
export class Holds {
  readonly #options: HoldsOptions;
  readonly #holds = new Map<string, Hold>();

  constructor(options: HoldsOptions) {
    this.#options = options;
    for (const { cwd, move, held } of options.store.moveHolds()) {
      this.#holds.set(cwd, { move, held, waiting: [], waiters: [] });
    }
  }

  /**
   * Refuses what would start a turn of a chat of folder `cwd`, make one there or take one back to
   * an earlier message, while a hold of it is taken (docs/hosts.md 4.3, step 2).
   */
  refuse(cwd: string): void {
    if (this.#holds.get(cwd)?.held === true) {
      throw moving();
    }
  }

  /** What tells a client that watches threads of each folder a hold is taken of. */
  lines(): string[] {
    return [...this.#holds].filter(([, hold]) => hold.held).map(([cwd]) => heldLine(cwd, true));
  }

  /**
   * Holds the chats of folder `cwd` for the move `move`, once none is busy: true as it's taken,
   * at once when it was already; false when the move released it first. Until then it tells
   * `holder` which chats it waits for, as they change. Refused while another move holds them.
   */
  async hold(cwd: string, move: string, holder: Holder): Promise<boolean> {
    const hold = this.#holds.get(cwd) ?? this.#start(cwd, move);
    if (hold.move !== move) {
      throw new HostError("conflict", "Another move holds this worktree's chats.");
    }
    if (hold.held) {
      return true;
    }
    const answered = Promise.withResolvers<boolean>();
    hold.waiters.push({ holder, answer: answered.resolve });
    if (hold.waiting.length > 0) {
      holder.send(eventLine("move.waiting", { cwd, threads: hold.waiting }));
    }
    this.changed(cwd);
    return await answered.promise;
  }

  /**
   * Looks again at what a hold of folder `cwd` waits for, as a chat there changed: takes it once
   * none is busy, and else tells its waiters the chats it waits for, when they changed.
   */
  changed(cwd: string): void {
    const hold = this.#holds.get(cwd);
    if (hold === undefined || hold.held) {
      return;
    }
    const busy = this.#options.busy(cwd);
    if (busy.length === 0) {
      hold.held = true;
      this.#options.store.keepMoveHold({ cwd, move: hold.move, held: true });
      this.#options.held(heldLine(cwd, true));
      for (const { answer } of hold.waiters.splice(0)) {
        answer(true);
      }
    } else if (!Bun.deepEquals(busy, hold.waiting)) {
      hold.waiting = busy;
      for (const { holder } of hold.waiters) {
        holder.send(eventLine("move.waiting", { cwd, threads: busy }));
      }
    }
  }

  /** Refuses what needs the move `move` to hold the chats of folder `cwd`, unless it does. */
  holding(cwd: string, move: string): void {
    const hold = this.#holds.get(cwd);
    if (hold?.move !== move || !hold.held) {
      throw new HostError("conflict", "That move doesn't hold this worktree's chats.");
    }
  }

  /** The folder whose chats the move `move` holds, or waits to, if any. */
  of(move: string): string | undefined {
    for (const [cwd, hold] of this.#holds) {
      if (hold.move === move) {
        return cwd;
      }
    }
    return undefined;
  }

  /** Ends the hold of folder `cwd`, or its wait, whichever move's it is; nothing when none. */
  end(cwd: string): void {
    const hold = this.#holds.get(cwd);
    if (hold === undefined) {
      return;
    }
    this.#holds.delete(cwd);
    this.#options.store.dropMoveHold(cwd);
    if (hold.held) {
      this.#options.held(heldLine(cwd, false));
    }
    for (const { answer } of hold.waiters.splice(0)) {
      answer(false);
    }
  }

  /** Stops answering `holder`, which has gone: the holds it waited for stay their moves'. */
  drop(holder: Holder): void {
    for (const hold of this.#holds.values()) {
      hold.waiters = hold.waiters.filter((waiter) => waiter.holder !== holder);
    }
  }

  /** A hold of folder `cwd` for the move `move`, kept, not taken yet. */
  #start(cwd: string, move: string): Hold {
    const hold: Hold = { move, held: false, waiting: [], waiters: [] };
    this.#holds.set(cwd, hold);
    this.#options.store.keepMoveHold({ cwd, move, held: false });
    return hold;
  }
}

/** What tells a client that watches threads whether a hold of folder `cwd` is taken. */
function heldLine(cwd: string, held: boolean): string {
  return eventLine("folder.held", { cwd, held });
}
