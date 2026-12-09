import type { CliChats } from "../cli/chats";
import type { Places } from "../place/place";
import type { Arrival } from "../protocol/arrival";
import type { Handed } from "../protocol/moves";
import type { Conversations, Provider } from "../providers/provider";
import type { Store } from "../store/store";
import type { Threads } from "../threads/threads";
import { handOver, type Kept } from "./handover";
import type { Holder } from "./holds";
import { takeIn } from "./takein";

/** A hand-over under way: the pieces it has yet to give. */
type Pieces = AsyncIterator<Handed, void, undefined>;

export interface Options {
  readonly store: Store;
  readonly threads: Threads;
  /** The chats that run in a provider's own CLI. */
  readonly cli: CliChats;
  readonly providers: readonly Provider[];
  /** The folder the messages' attachments are in. */
  readonly attachments: string;
  /** The place of each folder, where its chats' conversations are kept. */
  readonly places: Places;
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
  async handOver(cwd: string, move: string, holder: Holder): Promise<Handed | null> {
    this.#options.threads.holds.holding(cwd, move);
    const mine = this.#handOvers.get(holder) ?? new Map<string, Pieces>();
    this.#handOvers.set(holder, mine);
    const pieces = mine.get(cwd) ?? handOver(this.#kept(), cwd);
    mine.set(cwd, pieces);
    const next = await pieces.next();
    if (next.done === true) {
      mine.delete(cwd);
      return null;
    }
    return next.value;
  }

  /** Writes a piece of the chats arriving in `arrival.to.folder`. */
  async takeIn(arrival: Arrival, piece: Handed): Promise<void> {
    const { threads } = this.#options;
    await takeIn({ ...this.#kept(), announce: (thread) => {
      threads.announce(thread);
    } }, arrival, piece);
  }

  /**
   * Deletes the chats of folder `cwd`, with what their messages attach and their conversations'
   * files where the folder is, then ends any move's hold of them. The conversations' files go
   * first, so the chats are still there to forget again when that fails.
   */
  async forget(cwd: string): Promise<void> {
    const { store, threads, cli } = this.#options;
    const kept = this.#kept();
    const place = kept.places.of(cwd);
    const threadsThere = store.threadsIn(cwd).filter(({ parent }) => parent === null);
    const chats = store.cliChatsIn(cwd);
    const said = [
      ...threadsThere.map(({ provider, sessionId }) => ({ provider, id: sessionId })),
      ...chats.map(({ provider, conversation }) => ({ provider, id: conversation })),
    ];
    for (const { provider, id } of said) {
      const conversations = kept.conversations(provider);
      if (id !== null && conversations !== undefined) {
        await conversations.remove(place, id);
      }
    }
    for (const { id } of threadsThere) {
      threads.delete(id);
    }
    for (const { id } of chats) {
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
    const { store, attachments, providers, places } = this.#options;
    const conversations = (id: string): Conversations | undefined =>
      providers.find((provider) => provider.id === id)?.conversations;
    return { store, attachments, conversations, places };
  }
}
