import { z } from "zod";

import { CatalogDigest, Release } from "./build";
import { WireError } from "./errors";
import { CliChatId, ThreadId } from "./ids";

/** The chat a pipe is for: one of Koyo's chat view, or one that runs in a provider's own CLI. */
export const PipeChat = z.union([
  z.strictObject({ chat: ThreadId }),
  z.strictObject({ cliChat: CliChatId }),
]);
export type PipeChat = z.infer<typeof PipeChat>;

/** The key a chat's pipes are kept by, a chat of the chat view's apart from a CLI chat's. */
export function pipeKey(chat: PipeChat): string {
  return "chat" in chat ? `chat:${chat.chat}` : `cli:${chat.cliChat}`;
}

/** What a container's process serves of app control: its build's catalog digest and release. */
const Build = { catalog: CatalogDigest, release: Release };

/** A window pipe's chat, and what the build of the process that asks for it serves. */
export const WindowParams = z.union([
  z.strictObject({ chat: ThreadId, ...Build }),
  z.strictObject({ cliChat: CliChatId, ...Build }),
]);
export type WindowParams = z.infer<typeof WindowParams>;

/** A window pipe, by the id the host gave it as it asked the window's app for it. */
const PipeId = z.string().min(1);

/** The container's worktree, `<work>/<name>`, which the app's window must list. */
const Worktree = z.string().min(1);

/**
 * What the host asks of the window that acts for a chat: to dial back and serve the window pipe
 * `pipe`, which a process of the container whose worktree is `worktree` asked for, its build
 * serving the catalog `catalog` of release `release`.
 */
export const Wanted = z.union([
  z.strictObject({ pipe: PipeId, chat: ThreadId, worktree: Worktree, ...Build }),
  z.strictObject({ pipe: PipeId, cliChat: CliChatId, worktree: Worktree, ...Build }),
]);

/**
 * What a container's processes open through its socket: pipes, each for one of that container's
 * chats, which the host holds the pipe to (`Containers`). The host's own socket opens none.
 */
export const pipeMethods = {
  /**
   * Makes the connection a pipe to the terminal daemon, held by the daemon to the container's
   * worktree: after the answer, the bytes either way are the daemon's own protocol, until either
   * end closes. A new one for the chat ends the one before; one the daemon can't be reached for
   * is refused, and ends the connection, as what came after it was the daemon's.
   */
  "pipe.terminals": { params: PipeChat, result: z.object({}) },
  /**
   * Makes the connection a pipe to the window that acts for the chat (`Showing`), whose app is
   * asked for it (`pipe.wanted`) and dials back to serve it: after the answer, the bytes either
   * way are app control's frames, until either end closes. Each chat's pipes are asked of their
   * window one at a time, a new one ending the one before once it's its turn. One no app window
   * shows the chat for, that its app refuses, or that waits past `HANDSHAKE_LIMIT` is refused,
   * and ends the connection; so is one whose window stops acting before it's served, as is a
   * pipe served then.
   */
  "pipe.window": { params: WindowParams, result: z.object({}) },
} satisfies Record<string, { params: z.ZodType; result: z.ZodType }>;

/**
 * What Koyo's app on a Mac tells the host of its windows, on the host's own socket: which CLI
 * chats they show, which with the chat view's that clients open says which window acts for each
 * chat (`Showing`), and the window pipes it serves or refuses.
 */
export const windowMethods = {
  /**
   * Makes the connection the app's end of window pipe `pipe`, which waits for it: after the
   * answer, the bytes either way are app control's frames. One that doesn't wait is `not_found`.
   */
  "pipe.serve": { params: z.object({ pipe: PipeId }), result: z.object({}) },
  /** Refuses window pipe `pipe`, which waits for it: its container's process is told `error`. */
  "pipe.refuse": { params: z.object({ pipe: PipeId, error: WireError }), result: z.object({}) },
  /**
   * A pane of a window shows CLI chat `chat`, until `cli.close`: as the person or an agent opens
   * it, an act on it; or `resume`, as the connection comes back or the window is restored, none.
   */
  "cli.open": {
    params: z.object({ chat: CliChatId, resume: z.boolean() }),
    result: z.object({}),
  },
  /** No pane of the window shows CLI chat `chat` any more. */
  "cli.close": { params: z.object({ chat: CliChatId }), result: z.object({}) },
} satisfies Record<string, { params: z.ZodType; result: z.ZodType }>;
