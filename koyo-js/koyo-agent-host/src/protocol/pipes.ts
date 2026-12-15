import { z } from "zod";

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
