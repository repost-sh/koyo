import { mkdirSync, rmSync } from "node:fs";
import { join } from "node:path";

import { log } from "../log";
import type { Places } from "../place/place";
import type { CliChatId } from "../protocol/ids";
import { type Handlers, HostError } from "../protocol/wire";
import type { Client } from "../server/client";
import { serveContainer, type Server } from "../server/server";
import type { Store } from "../store/store";

const ANOTHER_CONTAINER = "That chat isn't one of this container's.";

export interface ReportsOptions {
  /** The folder of the containers' sockets (`Folder.containers`). */
  readonly folder: string;
  /** The place of each folder: the container a chat's folder is in, if it's in one. */
  readonly places: Places;
  readonly store: Pick<Store, "cliChatFolders">;
}

/**
 * The sockets the CLI chats of each container report on, `<name>.sock` in the folder for
 * container `<name>`, which the container's proxy device of Incus's makes the container's own
 * `<data>/agents/host.sock`, so that a chat's reporter there runs as it does here (docs/cloud.md
 * 5). A container's opens as a chat of the container's starts, and as the host starts, for each
 * container its CLI chats kept are in.
 */
export class Reports {
  readonly #options: ReportsOptions;
  /** The sockets listening, by their container. */
  readonly #servers = new Map<string, Server>();

  constructor(options: ReportsOptions) {
    this.#options = options;
  }

  /**
   * Listens for the reports of the CLI chats of the container `cwd` is in, answering with
   * `handlers`, from now on: nothing for a folder of this machine's, or a container that has its
   * socket already.
   */
  open(cwd: string, handlers: Handlers<Client>): void {
    const name = this.#options.places.containerOf(cwd);
    if (name === null || this.#servers.has(name)) {
      return;
    }
    mkdirSync(this.#options.folder, { recursive: true, mode: 0o700 });
    const path = this.#path(name);
    rmSync(path, { force: true });
    this.#servers.set(name, serveContainer(path, handlers, name));
  }

  /**
   * Listens for the containers the CLI chats kept are in, as the host starts: a container whose
   * socket can't be made leaves the others theirs.
   */
  recover(handlers: Handlers<Client>): void {
    for (const cwd of new Set(this.#options.store.cliChatFolders().values())) {
      try {
        this.open(cwd, handlers);
      } catch (error) {
        log.warn(`The reports of the CLI chats in ${cwd} have no socket`, error);
      }
    }
  }

  /**
   * Refuses a report of chat `chat` that came in on container `from`'s socket when the chat isn't
   * one of that container's: one on the host's own socket, `from` `null`, goes.
   */
  check(chat: CliChatId, from: string | null): void {
    if (from === null) {
      return;
    }
    const cwd = this.#options.store.cliChatFolders().get(chat);
    if (cwd === undefined || this.#options.places.containerOf(cwd) !== from) {
      throw new HostError("not_allowed", ANOTHER_CONTAINER);
    }
  }

  /** Stops listening, and takes the sockets away. */
  stop(): void {
    for (const [name, server] of this.#servers) {
      server.stop();
      rmSync(this.#path(name), { force: true });
    }
    this.#servers.clear();
  }

  #path(name: string): string {
    return join(this.#options.folder, `${name}.sock`);
  }
}
