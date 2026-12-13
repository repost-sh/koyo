import { type ChildProcessByStdio, spawn } from "node:child_process";
import { rmSync } from "node:fs";
import type { Readable, Writable } from "node:stream";

import { log } from "../../log";
import type { Place } from "../../place/place";

/** How long a group has to end on SIGTERM before it's killed. */
const KILL_MS = 5_000;

/** The groups the host started and that may still run, by their leader's pid. */
const live = new Set<number>();

process.once("exit", () => {
  for (const pid of live) {
    signalGroup(pid, "SIGKILL");
  }
});

type Child = ChildProcessByStdio<Writable, Readable, Readable>;
type ExitListener = (code: number | null, signal: NodeJS.Signals | null) => void;
type ErrorListener = (error: Error) => void;

/** What starts a CLI subprocess in a detached process group. */
export interface ProcessOptions {
  readonly command: string;
  readonly args: readonly string[];
  readonly cwd?: string | undefined;
  readonly env?: Readonly<Record<string, string | undefined>> | undefined;
  readonly signal?: AbortSignal | undefined;
  /**
   * A file the process is handed and takes as it starts, which goes once it has ended, so one
   * it ended without taking is left nowhere.
   */
  readonly given?: string | undefined;
}

/** How a subprocess ended: its exit code or signal, or the spawn error if it never ran. */
export interface ExitStatus {
  readonly code: number | null;
  readonly signal: NodeJS.Signals | null;
  readonly error: Error | null;
}

/** The handle a process group exposes to SDK adapters and stdio transports. */
export interface ManagedProcess {
  readonly stdin: Writable;
  readonly stdout: Readable;
  readonly killed: boolean;
  readonly exitCode: number | null;
  readonly signalCode: NodeJS.Signals | null;
  readonly kill: (signal: NodeJS.Signals) => boolean;
  readonly on: (event: "exit" | "error", listener: ExitListener | ErrorListener) => void;
  readonly once: (event: "exit" | "error", listener: ExitListener | ErrorListener) => void;
  readonly off: (event: "exit" | "error", listener: ExitListener | ErrorListener) => void;
}

/** A CLI process in its own process group, and the ways to end it cleanly. */
export class Group {
  readonly #child: Child;
  readonly #exited: Promise<ExitStatus>;
  #ended = false;

  private constructor(child: Child, label: string, given: string | undefined) {
    this.#child = child;
    const exited = Promise.withResolvers<ExitStatus>();
    this.#exited = exited.promise;
    child.once("exit", (code, signal) => {
      this.#ended = true;
      this.#signal("SIGTERM");
      this.#forget();
      untaken(given);
      exited.resolve({ code, signal, error: null });
    });
    child.once("error", (error) => {
      log.warn(`${label} failed`, error);
      this.#ended = true;
      this.#forget();
      untaken(given);
      exited.resolve({ code: null, signal: null, error });
    });
  }

  /**
   * Starts what `options` says in a group of its own; what it writes on stderr goes to
   * `stderr`, so its pipe never fills.
   */
  static start(
    options: ProcessOptions,
    stderr: (text: string) => void,
    label = "Agent process",
  ): Group {
    let child: Child;
    try {
      child = spawn(options.command, [...options.args], {
        ...(options.cwd === undefined ? {} : { cwd: options.cwd }),
        ...(options.env === undefined ? {} : { env: { ...options.env } }),
        stdio: ["pipe", "pipe", "pipe"],
        detached: true,
      });
    } catch (error: unknown) {
      untaken(options.given);
      throw error;
    }
    const group = new Group(child, label, options.given);
    if (child.pid !== undefined) {
      live.add(child.pid);
    }
    child.stderr.setEncoding("utf8");
    child.stderr.on("data", (text: string) => {
      stderr(text);
    });
    options.signal?.addEventListener("abort", () => {
      group.terminate().catch((error: unknown) => {
        log.warn(`Ending ${label} failed`, error);
      });
    }, { once: true });
    return group;
  }

  get stdin(): Writable {
    return this.#child.stdin;
  }

  get stdout(): Readable {
    return this.#child.stdout;
  }

  get exited(): Promise<ExitStatus> {
    return this.#exited;
  }

  /** The process handle; its `kill` signals the whole group. */
  get process(): ManagedProcess {
    const child = this.#child;
    const on = (event: "exit" | "error", listener: ExitListener | ErrorListener): void => {
      child.on(event, listener);
    };
    const once = (event: "exit" | "error", listener: ExitListener | ErrorListener): void => {
      child.once(event, listener);
    };
    const off = (event: "exit" | "error", listener: ExitListener | ErrorListener): void => {
      child.off(event, listener);
    };
    return {
      stdin: child.stdin,
      stdout: child.stdout,
      get killed() {
        return child.killed;
      },
      get exitCode() {
        return child.exitCode;
      },
      get signalCode() {
        return child.signalCode;
      },
      kill: (signal) => this.#signal(signal),
      on,
      once,
      off,
    };
  }

  /** Asks the group to end, and kills it if it hasn't after 5 s; resolves once it's gone. */
  async terminate(): Promise<void> {
    if (this.#ended) {
      return;
    }
    this.#signal("SIGTERM");
    const timer = setTimeout(() => {
      this.#signal("SIGKILL");
    }, KILL_MS);
    await this.#exited;
    clearTimeout(timer);
  }

  /** Ends the group now. */
  kill(): void {
    this.#signal("SIGKILL");
  }

  #signal(signal: NodeJS.Signals): boolean {
    const { pid } = this.#child;
    return pid === undefined ? this.#child.kill(signal) : signalGroup(pid, signal);
  }

  #forget(): void {
    const { pid } = this.#child;
    if (pid !== undefined) {
      live.delete(pid);
    }
  }
}

/**
 * The groups one session started in its chat's place, each a CLI process, ended together. What
 * they write on stderr is logged at debug as `label`'s, and handed to `heard` too.
 */
export class Groups {
  readonly #place: Place;
  readonly #label: string;
  readonly #heard: ((text: string) => void) | undefined;
  readonly #groups: Group[] = [];

  constructor(place: Place, label: string, heard?: (text: string) => void) {
    this.#place = place;
    this.#label = label;
    this.#heard = heard;
  }

  /** Starts a process in the place, in its own group, and returns its handle. */
  readonly spawn = (options: ProcessOptions): ManagedProcess => {
    const group = Group.start(this.#place.process(options), (text) => {
      log.debug(`${this.#label} printed: ${text.trim()}`);
      this.#heard?.(text);
    }, this.#label);
    this.#groups.push(group);
    return group.process;
  };

  /** Ends them all, as `Group.terminate` does each; resolves once they're gone. */
  async terminate(): Promise<void> {
    await Promise.all(this.#groups.map(async (group) => {
      await group.terminate();
    }));
  }

  /** Ends them all now. */
  kill(): void {
    for (const group of this.#groups) {
      group.kill();
    }
  }
}

/** Removes the file `given` a process was handed, which it didn't take, if one. */
function untaken(given: string | undefined): void {
  if (given !== undefined) {
    rmSync(given, { force: true });
  }
}

/**
 * Sends `signal` to the process group led by `pid`, so it reaches what the leader started
 * too; false when nothing of the group is left.
 */
export function signalGroup(pid: number, signal: NodeJS.Signals): boolean {
  try {
    process.kill(-pid, signal);
    return true;
  } catch {
    return false;
  }
}
