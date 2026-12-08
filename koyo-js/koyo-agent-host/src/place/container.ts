import { readFile } from "node:fs/promises";
import { basename, join } from "node:path";

import type { Env } from "../providers/shared/environment";
import type { ProcessOptions } from "../providers/shared/spawn";
import { failure, type Ran, ran } from "./exec";
import type { Place, PlacesOptions } from "./place";
import { projectName, storedConversation } from "./transcripts";

/** What a file read exits with when there's no file: sysexits' `EX_NOINPUT`. */
const NO_FILE = 66;

/** Prints the file `$1`, or exits with `NO_FILE` when there's none. */
const READ = `[ -e "$1" ] || exit ${String(NO_FILE)}; exec cat -- "$1"`;

/** Puts what comes on stdin in the file `$1`, whole or not at all, making its folders. */
const WRITE = 'mkdir -p -- "${1%/*}" && cat >"$1.koyo-$$" && mv -f -- "$1.koyo-$$" "$1"';

/**
 * Prints when each file named was last written, a line each, in seconds since the epoch to the
 * millisecond, as GNU's `stat` does following links; 0 for one that isn't there.
 */
const WRITTEN = [
  "for f; do",
  'if [ -e "$f" ]; then stat -L -c %.3Y -- "$f" || exit 1; else echo 0; fi;',
  "done",
].join(" ");

/** A line of `WRITTEN`'s: seconds, and their milliseconds. */
const WRITTEN_LINE = /^(\d+)(?:\.(\d{1,3})\d*)?$/u;

/** A folder of a container, as `options.koyo`'s `koyo container exec` reaches it. */
interface Reach {
  readonly options: Omit<PlacesOptions, "work">;
  readonly folder: string;
}

/** A script for the base's `sh`, with its arguments and what goes on its stdin. */
interface Script {
  /** What it does, as an error names it. */
  readonly what: string;
  readonly text: string;
  readonly args: readonly string[];
  readonly input?: string | Uint8Array;
}

/**
 * The folder `folder` of a container, which `options.koyo`'s `koyo container exec` reaches: its
 * programs run as the container's user in it, with the environment Koyo gives them alone, and its
 * files are read and written by plain programs of the container's base (docs/cloud.md 3.3).
 * Claude's folder and the files its chats' CLIs start with are the container's own, in its user's
 * home folder.
 */
export function container(options: Omit<PlacesOptions, "work">, folder: string): Place {
  const at: Reach = { options, folder };
  const claude = join(options.home, ".claude");
  return {
    process: (o) => exec(at, false, o),
    write: async (path, text) => {
      await write(at, path, text);
    },
    carry: async (path) => {
      await write(at, path, await readFile(path));
    },
    written: async (files) => {
      const what = "Reading when files were written";
      const times = await succeeded(at, { what, text: WRITTEN, args: files });
      const lines = times.toString("utf8").split("\n");
      return files.map((file, index) => [file, milliseconds(lines[index] ?? "")]);
    },
    conversation: async (sessionId, limit) => {
      return await storedConversation(sessionId, folder, limit, async () => {
        const what = "Reading a folder's real path";
        const real = (await succeeded(at, { what, text: "pwd -P", args: [] })).toString("utf8");
        const projects = join(claude, "projects", projectName(real.replace(/\n$/u, "")));
        return await read(at, join(projects, `${sessionId}.jsonl`));
      });
    },
    cliFiles: (files) => join(options.home, ".koyo", "chats", basename(files)),
    environment: () => ({
      ...options.given().vars,
      DISABLE_AUTOUPDATER: "1",
      CLAUDE_CONFIG_DIR: claude,
    }),
    koyoTools: false,
  };
}

/**
 * What runs `o` in the container's folder: `koyo container exec` of it, run in Koyo's data folder
 * here, `plain` for one of the base's programs rather than in a login shell. The environment is
 * the helper's own, which it gives the program, never its arguments.
 */
function exec(at: Reach, plain: boolean, o: ProcessOptions): ProcessOptions {
  return {
    command: at.options.koyo,
    args: [
      "container",
      "exec",
      ...(plain ? ["--plain"] : []),
      "--cwd",
      at.folder,
      "--",
      o.command,
      ...o.args,
    ],
    cwd: at.options.data,
    env: defined(o.env),
    signal: o.signal,
  };
}

/** Runs `script` with the base's `sh`, plainly, in the container's folder, to its end. */
async function shell(at: Reach, script: Script): Promise<Ran> {
  const run = { command: "/bin/sh", args: ["-c", script.text, "sh", ...script.args], env: {} };
  return await ran(exec(at, true, run), script.input ?? "", `${script.what} in a container`);
}

/** What `script` printed, run to its end; it throws when the script fails. */
async function succeeded(at: Reach, script: Script): Promise<Buffer> {
  return printed(script, await shell(at, script));
}

/** What `run` of `script` printed; it throws when the script failed. */
function printed(script: Script, run: Ran): Buffer {
  if (run.status.code !== 0) {
    throw failure(`${script.what} in a container`, run);
  }
  return run.stdout;
}

/** The bytes of the file at `path` in the container; `null` when there's none. */
async function read(at: Reach, path: string): Promise<Buffer | null> {
  const script = { what: "Reading a file", text: READ, args: [path] };
  const run = await shell(at, script);
  return run.status.code === NO_FILE ? null : printed(script, run);
}

/** Puts `bytes` in the file at `path` in the container. */
async function write(at: Reach, path: string, bytes: string | Uint8Array): Promise<void> {
  await succeeded(at, { what: "Writing a file", text: WRITE, args: [path], input: bytes });
}

/** `env`'s variables that have a value: none when there's no `env`. */
function defined(env: ProcessOptions["env"]): Env {
  return Object.fromEntries(Object.entries(env ?? {}).flatMap(([name, value]) => {
    return value === undefined ? [] : [[name, value]];
  }));
}

/** A line of `WRITTEN`'s as milliseconds since the epoch. */
function milliseconds(line: string): number {
  const match = WRITTEN_LINE.exec(line);
  if (match === null) {
    throw new Error(`A container's \`stat\` printed ${JSON.stringify(line)} for a time.`);
  }
  const [, seconds = "0", fraction = ""] = match;
  return Number(seconds) * 1000 + Number(fraction.padEnd(3, "0"));
}
