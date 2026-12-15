import type { Places } from "./place/place";
import type { AnyChat } from "./protocol/chats";
import { HostError } from "./protocol/errors";
import type { Showing } from "./showing";
import type { Store } from "./store/store";

const ANOTHER_CONTAINER = "That chat isn't one of this container's.";
const NO_WINDOW = "No Mac with this chat open is connected to this server: Koyo's window tools "
  + "act in a window that shows the chat. Its terminal tools work without one.";

export interface ContainersOptions {
  /** The place of each folder: the container a chat's folder is in, if it's in one. */
  readonly places: Places;
  readonly store: Pick<Store, "cliChatFolders" | "thread">;
  /** Which app window shows and acts for each chat. */
  readonly showing: Showing;
}

/**
 * The chats of the server's Cloud worktrees' containers, as the gateway asks of them for each
 * container's door (docs/cloud.md 5): a container's processes reach the host through the door the
 * gateway keeps for it, which names the container as their caller, and the gateway asks which
 * device's window acts for a container's chat to pass the chat's calls of Koyo's app on to it.
 * Either is refused for a chat that isn't one of that container's.
 */
export class Containers {
  readonly #options: ContainersOptions;

  constructor(options: ContainersOptions) {
    this.#options = options;
  }

  /**
   * Refuses a call about chat `chat` that came in from container `from`, through its door or
   * naming it, when the chat isn't one of that container's: one of this machine's or a device's,
   * `from` `null`, goes.
   */
  check(chat: AnyChat, from: string | null): void {
    if (from !== null && this.#containerOf(chat) !== from) {
      throw new HostError("not_allowed", ANOTHER_CONTAINER);
    }
  }

  /**
   * The device whose window acts for chat `chat` of container `container`, by its key in hex: a
   * window of Koyo's app on a Mac of the pool, which the gateway passes the chat's calls of the app
   * on to. Refused, `app_not_running`, while no device's window acts for it, which may change.
   */
  actingDevice(container: string, chat: AnyChat): string {
    this.check(chat, container);
    const acting = this.#options.showing.acting(chat);
    switch (acting?.caller.kind) {
      case "device": {
        return acting.caller.key;
      }
      case "here":
      case "container":
      case undefined: {
        throw new HostError("app_not_running", NO_WINDOW, { retryable: true });
      }
    }
  }

  /** The container chat `chat`'s folder is in; `null` for one here, or a chat the host hasn't. */
  #containerOf(chat: AnyChat): string | null {
    const { store, places } = this.#options;
    const cwd = "chat" in chat
      ? store.thread(chat.chat)?.cwd
      : store.cliChatFolders().get(chat.cliChat);
    return cwd === undefined ? null : places.containerOf(cwd);
  }
}
