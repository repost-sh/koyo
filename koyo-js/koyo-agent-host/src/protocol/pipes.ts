import { z } from "zod";

import { CliChatId, ThreadId } from "./ids";

/** The chat a pipe is for: one of Koyo's chat view, or one that runs in a provider's own CLI. */
export const PipeChat = z.union([
  z.strictObject({ chat: ThreadId }),
  z.strictObject({ cliChat: CliChatId }),
]);
export type PipeChat = z.infer<typeof PipeChat>;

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
} satisfies Record<string, { params: z.ZodType; result: z.ZodType }>;
