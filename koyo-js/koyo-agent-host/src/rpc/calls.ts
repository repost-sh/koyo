import type { HandlerContext } from "@connectrpc/connect";

import type { Host } from "../host";
import type { AnyChat } from "../protocol/chats";
import { ThreadId } from "../protocol/ids";
import { id } from "./convert/values";
import { session } from "./served";
import type { Sessions } from "./sessions";

/**
 * What the host's services serve with: the host, the sessions its clients keep, and word that it
 * stops, which ends every stream it serves.
 */
export interface Served {
  readonly host: Host;
  readonly sessions: Sessions;
  readonly stopping: AbortSignal;
}

/** What ends a stream the call `context` is of: its own end, or the host's. */
export function streaming(served: Served, context: HandlerContext): AbortSignal {
  return AbortSignal.any([context.signal, served.stopping]);
}

/** The chat the call `context` is of acts on, by the window its session is, if it's one. */
export function acted(served: Served, context: HandlerContext, chat: AnyChat): void {
  const window = session(context);
  if (window !== undefined) {
    served.host.showing.acted(chat, window);
  }
}

/** The chat `threadId` names. */
export function chatOf(threadId: string): ThreadId {
  return id(ThreadId, threadId, "A chat");
}

/** How many changes the session of the call `context` was sent by its follows of the chats. */
export function told(context: HandlerContext): bigint {
  return BigInt(session(context)?.told ?? 0);
}
