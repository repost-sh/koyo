import type { CliChats } from "../cli/chats";
import type { Arrival } from "../protocol/arrival";
import type { Handed } from "../protocol/moves";
import type { Conversations, Provider } from "../providers/provider";
import type { Store } from "../store/store";
import type { Threads } from "../threads/threads";
import { handOver, type Kept } from "./handover";
import type { Holder } from "./holds";
import { takeIn } from "./takein";

/** A hand-over under way: the pieces it has yet to give. */
type Pieces = Iterator<Handed, void, undefined>;

export interface Options {
  readonly store: Store;
  readonly threads: Threads;
  /** The chats that run in a provider's own CLI. */
  readonly cli: CliChats;
  readonly providers: readonly Provider[];
  /** The folder the messages' attachments are in. */
  readonly attachments: string;
}

/**
 * What a workspace service asks of this host as it moves a worktree to another (docs/hosts.md
 * 4.3): the worktree's chats held for the move, handed over piece by piece, taken in, and
 * forgotten. A hold is the move's, and ends only with its release or with the chats forgotten; a
 * hand-over under way is the client's that asked, and goes with it.
 */
export class Moves {
  readonly #options: Options;
  /** Each client's hand-overs under way, by the folder of the chats it hands over. */
  readonly #handOvers = new Map<Holder, Map<string, Pieces>>();

  constructor(options: Options) {
    this.#options = options;
  }

  /** Holds the chats of folder `cwd` for the move `move`, `holder` waiting (`move.hold`). */
  async hold(cwd: string, move: string, holder: Holder): Promise<boolean> {
    return await this.#options.threads.holds.hold(cwd, move, holder);
  }

  /** Ends the move `move`'s hold of a worktree's chats, or its wait for one, and any hand-over. */
  release(move: string): void {
    const cwd = this.#options.threads.holds.of(move);
    if (cwd !== undefined) {
      this.#end(cwd);
    }
  }

  /**
   * The next piece of the chats of folder `cwd`, which the move `move` holds, for `holder`;
   * `null` after the last, and the next ask starts over.
   */
  handOver(cwd: string, move: string, holder: Holder): Handed | null {
    this.#options.threads.holds.holding(cwd, move);
    const mine = this.#handOvers.get(holder) ?? new Map<string, Pieces>();
    this.#handOvers.set(holder, mine);
    const pieces = mine.get(cwd) ?? handOver(this.#kept(), cwd);
    mine.set(cwd, pieces);
    const next = pieces.next();
    if (next.done === true) {
      mine.delete(cwd);
      return null;
    }
    return next.value;
  }

  /** Writes a piece of the chats arriving in `arrival.to.folder`. */
  takeIn(arrival: Arrival, piece: Handed): void {
    const { threads } = this.#options;
    takeIn({ ...this.#kept(), announce: (thread) => {
      threads.announce(thread);
    } }, arrival, piece);
  }

  /**
   * Deletes the chats of folder `cwd`, with what their messages attach and their conversations'
   * files, then ends any move's hold of them.
   */
  forget(cwd: string): void {
    const { store, threads, cli } = this.#options;
    const kept = this.#kept();
    for (const { id, provider, sessionId, parent } of store.threadsIn(cwd)) {
      if (parent === null) {
        threads.delete(id);
        if (sessionId !== null) {
          kept.conversations(provider)?.remove(sessionId, cwd);
        }
      }
    }
    for (const { id, provider, conversation } of store.cliChatsIn(cwd)) {
      if (conversation !== null) {
        kept.conversations(provider)?.remove(conversation, cwd);
      }
      cli.forget(id);
    }
    this.#end(cwd);
  }

  /** Forgets `holder`, which has gone: its hand-overs end, and it waits for no hold. */
  drop(holder: Holder): void {
    this.#options.threads.holds.drop(holder);
    this.#handOvers.delete(holder);
  }

  /** Ends the hold of the chats of folder `cwd`, and every hand-over of them. */
  #end(cwd: string): void {
    this.#options.threads.holds.end(cwd);
    for (const mine of this.#handOvers.values()) {
      mine.delete(cwd);
    }
  }

  #kept(): Kept {
    const { store, attachments, providers } = this.#options;
    const conversations = (id: string): Conversations | undefined =>
      providers.find((provider) => provider.id === id)?.conversations;
    return { store, attachments, conversations };
  }
}
