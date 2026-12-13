import { z } from "zod";

import { CliChatSummary } from "./cli";
import { ItemId, ThreadId } from "./ids";
import { Rows } from "./methods";
import { AccountLimits, Beside, NoticeLevel, Thread, ThreadSummary } from "./model";
import { Wanted } from "./pipes";

export const events = {
  /** A thread as lists show it, to clients that watch threads, when what they show changed. */
  "thread.summary": ThreadSummary,
  /** A thread deleted, to clients that watch threads. */
  "thread.removed": z.object({ threadId: ThreadId }),
  /** The rows one step of a thread's actor changed, whole, to clients that opened it; the
   * thread itself only when it changed. */
  "thread.changed": Rows.extend({
    threadId: ThreadId,
    seq: z.int().nonnegative(),
    thread: Thread.nullable(),
  }),
  /** What a thread's agent runs beside its turn, as that changes, to clients that opened it. */
  "thread.beside": z.object({ threadId: ThreadId, beside: Beside }),
  /**
   * Whether a move holds the chats of folder `cwd`, to clients that watch threads: each folder
   * held as the watch starts, ahead of the watch's answer, then each as that changes. No turn of
   * a held chat starts, and no chat is made in the folder.
   */
  "folder.held": z.object({ cwd: z.string(), held: z.boolean() }),
  /** Text a streaming item grew by, in order after the step that made the item. */
  "item.appended": z.object({ threadId: ThreadId, itemId: ItemId, text: z.string() }),
  "host.notice": z.object({ level: NoticeLevel, message: z.string() }),
  /**
   * How the providers stand may be other than the host last said (`providers.status`), to clients
   * that watch threads: what its processes are given of the pool's account in use became another,
   * as the gateway's process keeps it on this device (`Folder.given`), so Claude Code runs as
   * another account from now on, or as none. A client that shows how they stand asks again.
   */
  "providers.changed": z.object({}),
  /** What a chat's response said of the account's limits, to clients that watch threads. */
  "account.limits": AccountLimits,
  /**
   * A chat that runs in a provider's own CLI as lists show it, to clients that watch threads:
   * each one the host has heard from as the watch starts, ahead of the watch's answer, then
   * each as what it shows changes.
   */
  "cli.summary": CliChatSummary,
  /**
   * The chats a hold of folder `cwd` waits for (`move.hold`), to the client that asked: as the
   * wait starts, then each time they change.
   */
  "move.waiting": z.object({ cwd: z.string(), threads: z.array(ThreadId) }),
  /**
   * A container's process asks for a window pipe of a chat, to the window that acts for the
   * chat alone (`Showing`): its app dials back and serves it (`pipe.serve`), or refuses it
   * (`pipe.refuse`). One chat's are asked one at a time.
   */
  "pipe.wanted": Wanted,
} satisfies Record<string, z.ZodType>;

export type EventName = keyof typeof events;
export type EventParams<E extends EventName> = z.infer<(typeof events)[E]>;
