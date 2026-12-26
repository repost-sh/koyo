import type { Holds } from "../move/holds";
import type { Place } from "../place/place";
import type { AccountLimits } from "../protocol/limits";
import type { Thread, ThreadSummary } from "../protocol/model";
import type { ChatView, Config } from "../providers/provider";
import type { Store } from "../store/store";
import type { ThreadActor } from "./actor";
import type { Pictures } from "./renditions";

export interface Context {
  readonly store: Store;
  /** The chat view of the provider the thread's agent runs on. */
  readonly chatView: ChatView;
  /** Koyo's settings for the agents, as they are now. */
  readonly config: () => Config;
  /** Where the thread's folder is, which its agent's Koyo tools start in. */
  readonly place: Place;
  /** The folder the messages' attachments are in. */
  readonly attachments: string;
  /** The pictures among them, with their light copies. */
  readonly pictures: Pictures;
  readonly now: () => string;
  /** Tells the threads' watchers that what lists show of the thread changed. */
  readonly summarized: (summary: ThreadSummary) => void;
  /** Tells the threads a step changed the thread, which may have begun its work or ended it. */
  readonly changed: (thread: Thread) => void;
  /** The moves' holds of worktrees' chats, which refuse a turn of a held chat. */
  readonly holds: Pick<Holds, "refuse">;
  /** Tells the threads' watchers what a response said of the account's limits. */
  readonly limited: (limits: AccountLimits) => void;
  /** Tells the threads a session ran a turn, so the least recently used one closes first. */
  readonly sessionUsed: (actor: ThreadActor) => void;
  /** The actor of a subagent's new thread, working on `prompt`; `stop` asks it to stop. */
  readonly spawn: (thread: Thread, prompt: string, stop: () => void) => ThreadActor;
}

/**
 * What a thread's state tells beyond its subscribers, the moves' holds it answers to, the time,
 * and where it reads the pictures its answers show and keeps them.
 */
export type Told = Pick<
  Context,
  "summarized" | "limited" | "changed" | "holds" | "pictures" | "place" | "now"
>;
