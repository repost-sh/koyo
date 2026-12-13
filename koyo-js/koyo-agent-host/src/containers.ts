import { mkdirSync, rmSync } from "node:fs";
import { join } from "node:path";

import { log } from "./log";
import { Terminals } from "./pipes/terminals";
import type { Windows } from "./pipes/window";
import type { Places } from "./place/place";
import type { CliChatId } from "./protocol/ids";
import type { Result } from "./protocol/methods";
import { type PipeChat, pipeKey, type WindowParams } from "./protocol/pipes";
import { type Handlers, HostError } from "./protocol/wire";
import type { Client } from "./server/client";
import { serveContainer, type Server } from "./server/server";
import type { Store } from "./store/store";

const ANOTHER_CONTAINER = "That chat isn't one of this container's.";
const OWN_SOCKET = "The host's own socket opens no pipe: a container's socket does, for its chats.";

export interface ContainersOptions {
  /** The folder of the containers' sockets (`Folder.containers`). */
  readonly folder: string;
  /** The terminal daemon's socket for containers (`Folder.terminals`). */
  readonly terminals: string;
  /** The place of each folder: the container a chat's folder is in, if it's in one. */
  readonly places: Places;
  readonly store: Pick<Store, "cliChatFolders" | "thread">;
  /** The window pipes of the chats, which a container's `pipe.window` asks for. */
  readonly windows: Windows;
  /**
   * What the containers' sockets answer with: the host's handlers, which are made with the
   * containers they answer for, and so after them.
   */
  readonly answers: () => Handlers<Client>;
}

/**
 * The socket of each container on the host, `<name>.sock` in the folder for container `<name>`,
 * which the container's proxy device of Incus's makes the container's own
 * `<data>/agents/host.sock` (docs/cloud.md 5): its door. Its processes say hello on it, report
 * what their CLI chats say, and open pipes for its chats, the host holding each to that
 * container. A container's opens as a session of a chat there is given its place, as a CLI chat
 * there launches, and as the host starts, for each container its CLI chats kept are in.
 */
export class Containers {
  readonly #options: ContainersOptions;
  /** The sockets listening, by their container. */
  readonly #servers = new Map<string, Server>();
  /** The terminal pipe of each chat, by `pipeKey`. */
  readonly #terminals = new Map<string, Terminals>();

  constructor(options: ContainersOptions) {
    this.#options = options;
  }

  /**
   * Listens on the socket of the container `cwd` is in, from now on: nothing for a folder of this
   * machine's, or a container that has its socket already.
   */
  open(cwd: string): void {
    const name = this.#options.places.containerOf(cwd);
    if (name === null || this.#servers.has(name)) {
      return;
    }
    mkdirSync(this.#options.folder, { recursive: true, mode: 0o700 });
    const path = this.#path(name);
    rmSync(path, { force: true });
    this.#servers.set(name, serveContainer(path, this.#options.answers(), name));
  }

  /**
   * Listens for the containers the CLI chats kept are in, as the host starts: a container whose
   * socket can't be made leaves the others theirs.
   */
  recover(): void {
    for (const cwd of new Set(this.#options.store.cliChatFolders().values())) {
      try {
        this.open(cwd);
      } catch (error) {
        log.warn(`The socket of the container of the CLI chats in ${cwd} wasn't made`, error);
      }
    }
  }

  /**
   * Refuses a report of chat `chat` that came in on container `from`'s socket when the chat isn't
   * one of that container's: one on the host's own socket, `from` `null`, goes.
   */
  check(chat: CliChatId, from: string | null): void {
    if (from !== null && this.#containerOf({ cliChat: chat }) !== from) {
      throw new HostError("not_allowed", ANOTHER_CONTAINER);
    }
  }

  /**
   * Makes `client` a pipe to the terminal daemon for `chat`, which must be one of the container
   * whose socket it came on: the daemon is told the container's worktree, and holds the pipe to
   * it. The pipe the chat had before ends.
   */
  async terminals(chat: PipeChat, client: Client): Promise<Result<"pipe.terminals">> {
    const from = this.#asker(chat, client);
    const key = pipeKey(chat);
    this.#terminals.get(key)?.end();
    const piping = new Terminals({
      daemon: this.#options.terminals,
      worktree: this.#options.places.worktree(from),
      client,
      ended: () => {
        if (this.#terminals.get(key) === piping) {
          this.#terminals.delete(key);
        }
      },
    });
    this.#terminals.set(key, piping);
    await piping.made;
    return {};
  }

  /**
   * Makes `client` a window pipe of the chat `asked` names, which must be one of the container
   * whose socket it came on: the window that acts for the chat is asked for it, and told the
   * container's worktree (`Windows`).
   */
  async window(asked: WindowParams, client: Client): Promise<Result<"pipe.window">> {
    const from = this.#asker(asked, client);
    await this.#options.windows.ask(asked, this.#options.places.worktree(from), client);
    return {};
  }

  /** Stops listening, and takes the sockets away; the pipes end with their clients. */
  stop(): void {
    for (const [name, server] of this.#servers) {
      server.stop();
      rmSync(this.#path(name), { force: true });
    }
    this.#servers.clear();
  }

  /**
   * The container whose socket `client` came on to ask for a pipe of `chat`, which must be one of
   * that container's: refused on the host's own socket, and for another's chat.
   */
  #asker(chat: PipeChat, client: Client): string {
    const from = client.container;
    if (from === null) {
      throw new HostError("not_allowed", OWN_SOCKET);
    }
    if (this.#containerOf(chat) !== from) {
      throw new HostError("not_allowed", ANOTHER_CONTAINER);
    }
    return from;
  }

  /** The container chat `chat`'s folder is in; `null` for one here, or a chat the host hasn't. */
  #containerOf(chat: PipeChat): string | null {
    const { store, places } = this.#options;
    const cwd = "chat" in chat
      ? store.thread(chat.chat)?.cwd
      : store.cliChatFolders().get(chat.cliChat);
    return cwd === undefined ? null : places.containerOf(cwd);
  }

  #path(name: string): string {
    return join(this.#options.folder, `${name}.sock`);
  }
}
