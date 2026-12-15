import type { CliChatId, ThreadId } from "./ids";

/** A chat of either kind: one of Koyo's chat view, or one that runs in a provider's own CLI. */
export type AnyChat = { readonly chat: ThreadId } | { readonly cliChat: CliChatId };

/** The key a chat is kept by, a chat of the chat view's apart from a CLI chat's. */
export function chatKey(chat: AnyChat): string {
  return "chat" in chat ? `chat:${chat.chat}` : `cli:${chat.cliChat}`;
}
