import { z } from "zod";

import { Arrival } from "./arrival";
import { CliChatId, ThreadId } from "./ids";
import { Item, Piece, ProviderId, Request, Run, Thread } from "./model";

const Offset = z.int().nonnegative();

/**
 * A piece of a worktree's chats as one host hands them over and another takes them in
 * (docs/hosts.md 4.3, step 8), in the order the taking host writes them as they come: each
 * thread, then its rows, as the store has them; each chat that runs in a provider's own CLI;
 * each file the chats' messages attach; each file of a provider's conversation, its transcript
 * and what the provider files beside it. A row or a file's bytes go in pieces of
 * `ATTACHMENT_PIECE_BYTES` at most, under the longest line the connection that relays them takes.
 */
export const Handed = z.discriminatedUnion("kind", [
  /** A thread as stored, with its latest change number, which a client resyncs from. */
  z.object({ kind: z.literal("thread"), thread: Thread, head: Offset }),
  z.object({
    kind: z.literal("rows"),
    threadId: ThreadId,
    runs: z.array(Run),
    items: z.array(Item),
    requests: z.array(Request),
  }),
  /** A chat in a provider's own CLI, and the conversation its CLI last said it's in. */
  z.object({
    kind: z.literal("cli"),
    chat: CliChatId,
    provider: ProviderId,
    conversation: z.string().min(1).nullable(),
  }),
  /** The bytes of a file in the attachments folder from `offset`. */
  z.object({ kind: z.literal("attachment"), file: z.string().min(1), offset: Offset, data: Piece }),
  /**
   * The bytes from `offset` of a file of conversation `id` of `provider`, by its path from the
   * folder the provider keeps the worktree's conversations in.
   */
  z.object({
    kind: z.literal("conversation"),
    provider: ProviderId,
    id: z.string().min(1),
    path: z.string().min(1),
    offset: Offset,
    data: Piece,
  }),
]);
export type Handed = z.infer<typeof Handed>;

/** A worktree's chats, by the checkout's folder, as threads name their `cwd`. */
const Folder = z.object({ cwd: z.string().min(1) });
/** A move, by the id its workspace service gave it. */
const Move = z.string().min(1);
/** A worktree's chats, and the move that holds them or asks to. */
const Holding = Folder.extend({ move: Move });
/**
 * A chat of a worktree, and whether it's at work: a turn running, a subagent or a task beside it,
 * or a question waiting on its person.
 */
const Chat = z.object({ threadId: ThreadId, atWork: z.boolean() });
const Empty = z.object({});

/**
 * What a workspace service asks of the agent hosts as it moves a worktree (docs/hosts.md 4.3):
 * the source's holds the worktree's chats for the move and hands them over, the destination's
 * takes them in, and the source then forgets them. A hold is the move's, kept until the move
 * releases it or the chats are forgotten, whichever client asks and whether the host restarted
 * meanwhile; a hand-over under way is the client's that asked, and goes with it.
 */
export const moveMethods = {
  /**
   * Holds the chats of folder `cwd` for the move `move`: answers once none is at work, waits on
   * its person or runs a task in the background, and from then on no turn of them starts until
   * the move ends. While it waits it tells the client which chats it waits for (`move.waiting`),
   * and the chats stay usable. Asked again for the same move, on any connection, it waits for
   * the same hold, answering at once once it's taken. `held` false when the move released it
   * first; refused while another move holds the folder.
   */
  "move.hold": { params: Holding, result: z.object({ held: z.boolean() }) },
  /** Ends the move's hold, or its wait for one; nothing when it has neither. */
  "move.release": { params: z.object({ move: Move }), result: Empty },
  /**
   * The chats of folder `cwd`, not subagents, in the order of their ids, each with whether it's
   * at work: what a move of the worktree takes, and waits for.
   */
  "move.chats": { params: Folder, result: z.object({ chats: z.array(Chat) }) },
  /**
   * The next piece of the chats of `cwd`, which the move holds, starting over once one came
   * back `null` after the last.
   */
  "move.handOver": { params: Holding, result: z.object({ piece: Handed.nullable() }) },
  /**
   * Writes a piece another host handed over, for the worktree arriving in `arrival.to.folder`,
   * which its chats live in from now on and which their agents are told of. Refuses a chat this
   * host has already.
   */
  "move.takeIn": { params: z.object({ arrival: Arrival, piece: Handed }), result: Empty },
  /**
   * Deletes the chats of `cwd` from this host, with what they attach and their conversations'
   * files, and ends any move's hold of them: the source's, once the destination has them, or
   * the destination's, undoing a take-in that failed.
   */
  "move.forget": { params: Folder, result: Empty },
} satisfies Record<string, { params: z.ZodType; result: z.ZodType }>;
