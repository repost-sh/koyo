import { isAbsolute, join, relative, resolve, sep } from "node:path";

import type { SessionMessage } from "@anthropic-ai/claude-agent-sdk";

import type { Env } from "../providers/shared/environment";
import type { Given } from "../providers/shared/given";
import type { ProcessOptions } from "../providers/shared/spawn";
import type { ReadPiece } from "../threads/attachments";
import { container } from "./container";
import { here } from "./here";

/** The socket of a server's Incus, which runs its worktrees' containers. */
export const INCUS = "/var/lib/incus/unix.socket";

/**
 * The folder of a server's worktrees, each in the container named as its folder here: a folder
 * under `<WORK>/<name>` is in container `<name>` (docs/cloud.md C11, 3.2).
 */
export const WORK = "/var/lib/koyo/work";

/**
 * The home folder of a container's user, `koyo`, which holds what the container keeps of its
 * own: Claude's configuration folder, `.claude` (docs/cloud.md 3.3), and the files its chats'
 * CLIs are started with.
 */
export const CONTAINER_HOME = "/home/koyo";

/**
 * Where a chat's provider runs it, for a folder of the chat's: this machine, or the container the
 * folder is in (docs/cloud.md 5). Everything the host does with the chat's processes and files
 * goes through it.
 */
export interface Place {
  /**
   * What starts `o` in the place's folder: `o` itself on this machine; in a container,
   * `koyo container exec` of it there, its environment a file the helper takes, never the
   * helper's own environment nor its arguments.
   */
  readonly process: (o: ProcessOptions) => ProcessOptions;
  /** Puts `text` in the file at `path` in the place, in the folders it's in, made if need be. */
  readonly write: (path: string, text: string) => Promise<void>;
  /**
   * Puts this machine's file at `path` at the same path in the place, for a program there to
   * read: nothing to do on this machine.
   */
  readonly carry: (path: string) => Promise<void>;
  /**
   * Each of `files`, by its path from the place's folder, in order, with when it was last
   * written, in milliseconds since the epoch; 0 for one that isn't there.
   */
  readonly written: (files: readonly string[]) => Promise<readonly Written[]>;
  /**
   * The messages of Claude's conversation `sessionId` of the place's folder, at most `limit`
   * of them, as the Agent SDK reads them: on this machine from its own disk, as it finds them;
   * in a container from the transcript's bytes, read through the place (docs/cloud.md 5).
   */
  readonly conversation: (sessionId: string, limit?: number) => Promise<SessionMessage[]>;
  /** Claude's configuration folder in the place, which it keeps its conversations in. */
  readonly claude: string;
  /** The real path of the place's folder there, which Claude names a folder of its after. */
  readonly realPath: () => Promise<string>;
  /** Up to `ATTACHMENT_PIECE_BYTES` of the file at `path` in the place, from byte `offset`. */
  readonly readAt: (path: string, offset: number) => Promise<ReadPiece>;
  /**
   * Writes base64 `data` in the file at `path` in the place, from byte `offset`: at 0 it makes
   * the file, its folders too, and refuses one that's there; further on, the file must be there.
   */
  readonly writeAt: (path: string, offset: number, data: string) => Promise<void>;
  /**
   * The files at each of `names` in the folder `folder` of the place, by their paths from it, in
   * no order: one that's a file itself, every file under one that's a folder, following a link
   * only as the name; none for a name with nothing there, nor without the folder.
   */
  readonly list: (folder: string, names: readonly string[]) => Promise<string[]>;
  /** Removes each of `paths` in the place, a folder with all in it; one not there is gone. */
  readonly remove: (paths: readonly string[]) => Promise<void>;
  /**
   * The folder in the place for the files a chat's CLI is started with, of those this machine
   * keeps in the folder `files`: that folder on this machine; in a container, one of the
   * container's own, in its user's home folder.
   */
  readonly cliFiles: (files: string) => string;
  /**
   * The environment a harness's process starts with in the place, of `here`, the one it starts
   * with on this machine: that one here; in a container, Koyo's additions alone (docs/cloud.md
   * 3.3).
   */
  readonly environment: (here: Env) => Env;
  /**
   * How a chat's agent in the place starts Koyo's MCP server, of `koyo`, the host's own: on this
   * machine `koyo mcp`; in a container `koyo mcp --in-container`, which reaches Koyo through the
   * container's door.
   */
  readonly koyoServer: (koyo: string) => KoyoServer;
}

/**
 * How a chat's agent starts Koyo's MCP server in a place: the program and its words. The provider
 * adds the environment that names the chat.
 */
export interface KoyoServer {
  readonly command: string;
  readonly args: readonly string[];
}

/** A file, and when it was last written. */
export type Written = readonly [file: string, at: number];

/**
 * Where a machine's containers are, which the host is told as `--incus`, `--work`, `--home` and
 * `--doors`, a server's for each left out, and tells `koyo container exec` in turn
 * (`koyo_place::Site`).
 */
export interface PlacesOptions {
  /** Koyo's own program on this machine, whose `koyo container exec` runs in a container. */
  readonly koyo: string;
  /** The socket of the Incus that runs the containers (`INCUS`). */
  readonly incus: string;
  /** The folder of the server's worktrees (`WORK`). */
  readonly work: string;
  /** The home folder of a container's user (`CONTAINER_HOME`). */
  readonly home: string;
  /**
   * The folder of the containers' doors, each `<doors>/<name>.sock` in its container, where the
   * containers' paths are this machine's, as a stand-in's are; `null` on a server, where each
   * container's door is at the host's own socket's path in it (`Layout::doors`).
   */
  readonly doors: string | null;
  /** Koyo's data folder, which the helper runs in on this machine. */
  readonly data: string;
  /**
   * The host's own folder, the user's alone, where the environment of a program in a container
   * is written for the helper to take.
   */
  readonly folder: string;
  /** What a process started now is given of the account in use (`readGiven`). */
  readonly given: () => Given;
}

/** The place of each folder: the container it's in, under the work folder, else this machine. */
export class Places {
  readonly #options: PlacesOptions;

  constructor(options: PlacesOptions) {
    this.#options = options;
  }

  /** Where `cwd` is. */
  of(cwd: string): Place {
    const name = this.containerOf(cwd);
    return name === null ? here(cwd) : container(this.#options, cwd, this.door(name));
  }

  /** The worktree of container `name`: its folder under the work folder, `<work>/<name>`. */
  worktree(name: string): string {
    return join(this.#options.work, name);
  }

  /** The name of the container `cwd` is in; `null` for a folder of this machine's. */
  containerOf(cwd: string): string | null {
    const from = relative(this.#options.work, resolve(cwd));
    const [name = ""] = from.split(sep);
    return name === "" || name === ".." || isAbsolute(from) ? null : name;
  }

  /**
   * The door of container `name`, as a path in it, as `Layout::door` has it: on a server the
   * host's own socket's path, `<data>/agents/host.sock`, where a container made by an earlier
   * build has its device and a CLI chat's reporter of the server's `koyo` dials it; with the
   * doors' folder, `<doors>/<name>.sock`.
   */
  door(name: string): string {
    const { doors, data } = this.#options;
    return doors === null ? join(data, "agents", "host.sock") : join(doors, `${name}.sock`);
  }
}
