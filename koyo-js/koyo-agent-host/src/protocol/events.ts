import type { CliChatSummary } from "./cli";
import type { ItemId, ThreadId } from "./ids";
import type { AccountLimits } from "./limits";
import type { Rows } from "./methods";
import type { Beside, NoticeLevel, Thread, ThreadSummary } from "./model";

/** A change to the chats as lists show them, told to whoever follows them (`Watcher`). */
export type ThreadsEvent =
  /** A chat as lists show it, as what they show changed. */
  | { readonly kind: "summary"; readonly summary: ThreadSummary }
  /** A chat deleted. */
  | { readonly kind: "removed"; readonly threadId: ThreadId }
  /**
   * Whether a move holds the chats of folder `cwd`: no turn of them starts, and no chat is made
   * there, while it does.
   */
  | { readonly kind: "folderHeld"; readonly cwd: string; readonly held: boolean }
  /**
   * How the providers stand may be other than the host last said: what its processes are given
   * of the pool's account in use became another, as the gateway's process keeps it on this device
   * (`Folder.given`), so Claude Code runs as another account from now on, or as none.
   */
  | { readonly kind: "providersChanged" }
  /** What a chat's response said of the account's limits. */
  | { readonly kind: "accountLimits"; readonly limits: AccountLimits }
  /** A chat that runs in a provider's own CLI, as what lists show of it changed. */
  | { readonly kind: "cliSummary"; readonly summary: CliChatSummary }
  /** Something the host says. */
  | { readonly kind: "notice"; readonly level: NoticeLevel; readonly message: string };

/** A change to a chat, told to whoever has it open (`Subscriber`). */
export type ThreadEvent =
  /** The rows one step of its actor changed, whole; the chat itself only when it changed. */
  | {
    readonly kind: "changed";
    readonly seq: number;
    readonly thread: Thread | null;
    readonly rows: Rows;
  }
  /** What its agent runs beside its turn, as that changed. */
  | { readonly kind: "beside"; readonly beside: Beside }
  /** Text a streaming row grew by, in order after the step that made the row. */
  | { readonly kind: "appended"; readonly itemId: ItemId; readonly text: string };

/** Whoever follows the chats as lists show them. */
export interface Watcher {
  readonly tell: (event: ThreadsEvent) => void;
}

/** Whoever has a chat open. */
export interface Subscriber {
  readonly tell: (event: ThreadEvent) => void;
}
