import type { CliChatId, ThreadId } from "./ids";
import type { Item, ProviderId, Request, Run, Thread } from "./model";

/**
 * A piece of a worktree's chats as one host hands them over and another takes them in
 * (docs/hosts.md 4.3, step 8), in the order the taking host writes them as they come: each
 * thread, then its rows, as the store has them; each chat that runs in a provider's own CLI;
 * each file the chats' messages attach; each file of a provider's conversation, its transcript
 * and what the provider files beside it. A row or a file's bytes go in pieces of
 * `ATTACHMENT_PIECE_BYTES` at most, base64, as the place reads and writes them.
 */
export type Handed =
  /** A thread as stored, with its latest change number, which a client resyncs from. */
  | { readonly kind: "thread"; readonly thread: Thread; readonly head: number }
  | {
    readonly kind: "rows";
    readonly threadId: ThreadId;
    readonly runs: Run[];
    readonly items: Item[];
    readonly requests: Request[];
  }
  /** A chat in a provider's own CLI, and the conversation its CLI last said it's in. */
  | {
    readonly kind: "cli";
    readonly chat: CliChatId;
    readonly provider: ProviderId;
    readonly conversation: string | null;
  }
  /** The bytes of a file in the attachments folder from `offset`. */
  | {
    readonly kind: "attachment";
    readonly file: string;
    readonly offset: number;
    readonly data: string;
  }
  /**
   * The bytes from `offset` of a file of conversation `id` of `provider`, by its path from the
   * folder the provider keeps the worktree's conversations in.
   */
  | {
    readonly kind: "conversation";
    readonly provider: ProviderId;
    readonly id: string;
    readonly path: string;
    readonly offset: number;
    readonly data: string;
  };

/**
 * A chat of a worktree, and whether it's at work: a turn running, a subagent or a task beside it,
 * or a question waiting on its person.
 */
export interface MoveChat {
  readonly threadId: ThreadId;
  readonly atWork: boolean;
}
