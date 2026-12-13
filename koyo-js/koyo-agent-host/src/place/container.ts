import { randomUUID } from "node:crypto";
import { writeFileSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { basename, join } from "node:path";

import { ATTACHMENT_PIECE_BYTES } from "../protocol/model";
import type { Env } from "../providers/shared/environment";
import type { ProcessOptions } from "../providers/shared/spawn";
import type { ReadPiece } from "../threads/attachments";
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

/** The block GNU's `dd` reads and writes a piece of a file in. */
const BLOCK = "bs=65536";

/**
 * Prints the size of the file `$1` on a line, then up to `$3` of its bytes from byte `$2`, as
 * GNU's `stat` and `dd` do.
 */
const READ_AT = [
  'stat -L -c %s -- "$1" &&',
  `exec dd if="$1" ${BLOCK} skip="$2" count="$3" iflag=skip_bytes,count_bytes status=none`,
].join(" ");

/** The size line `READ_AT` prints first. */
const SIZE_LINE = /^\d+$/u;

/**
 * Puts what comes on stdin in the file `$1` from byte `$2`, with GNU's `dd`, for the user alone:
 * from 0 it makes the file, its folders too, and refuses one that's there; further on, it writes
 * into the file there.
 */
const WRITE_AT = [
  "umask 077;",
  'if [ "$2" = 0 ]; then',
  'mkdir -p -- "${1%/*}" || exit 1;',
  `exec dd of="$1" ${BLOCK} conv=excl status=none;`,
  "fi;",
  `exec dd of="$1" ${BLOCK} seek="$2" oflag=seek_bytes conv=notrunc,nocreat status=none`,
].join(" ");

/**
 * Prints the files at each name after `$1` in the folder `$1`, each by its path from there and
 * after `./`, and a NUL: one that's a file itself, every file under one that's a folder,
 * following a link only as the name; nothing for a name with nothing there, nor without the
 * folder.
 */
const LIST = [
  '[ -d "$1" ] || exit 0; cd -- "$1" || exit 1; shift;',
  'for name; do if [ -e "$name" ]; then find -H "./$name" -type f -print0 || exit 1; fi; done',
].join(" ");

/** A folder of a container, as `options.koyo`'s `koyo container exec` reaches it. */
interface Reach {
  readonly options: PlacesOptions;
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
 * home folder. Its agents reach Koyo through `door`, the container's door as a path in it.
 */
export function container(options: PlacesOptions, folder: string, door: string): Place {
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
        const projects = join(claude, "projects", projectName(await realPath(at)));
        return await read(at, join(projects, `${sessionId}.jsonl`));
      });
    },
    claude,
    realPath: async () => await realPath(at),
    readAt: async (path, offset) => await readAt(at, path, offset),
    writeAt: async (path, offset, data) => {
      const what = "Writing a piece of a file";
      const args = [path, String(offset)];
      await succeeded(at, { what, text: WRITE_AT, args, input: Buffer.from(data, "base64") });
    },
    list: async (from, names) => await list(at, from, names),
    remove: async (paths) => {
      const what = "Removing files";
      await succeeded(at, { what, text: 'exec rm -rf -- "$@"', args: paths });
    },
    cliFiles: (files) => join(options.home, ".koyo", "chats", basename(files)),
    environment: () => ({
      ...options.given().vars,
      DISABLE_AUTOUPDATER: "1",
      CLAUDE_CONFIG_DIR: claude,
    }),
    koyoServer: (koyo) => ({ command: koyo, args: ["mcp", "--in-container", "--door", door] }),
  };
}

/**
 * What runs `o` in the container's folder: `koyo container exec` of it, told where the containers
 * are, run in Koyo's data folder here with the host's own environment, `plain` for one of the
 * base's programs rather than in a login shell. The program's environment, when it has one, is a
 * file of the host's folder the helper takes (`given`), never the helper's own environment nor
 * its arguments.
 */
function exec(at: Reach, plain: boolean, o: ProcessOptions): ProcessOptions {
  const { koyo, incus, work, home, doors, folder } = at.options;
  const file = given(folder, defined(o.env));
  return {
    command: koyo,
    args: [
      "container",
      "exec",
      "--incus",
      incus,
      "--work",
      work,
      "--home",
      home,
      ...(doors === null ? [] : ["--doors", doors]),
      ...(plain ? ["--plain"] : []),
      ...(file === undefined ? [] : ["--environment", file]),
      "--cwd",
      at.folder,
      "--",
      o.command,
      ...o.args,
    ],
    cwd: at.options.data,
    signal: o.signal,
    given: file,
  };
}

/**
 * `env` in a new file of `folder`, the user's alone, under a name that says nothing of it: each
 * variable `NAME=value` and a NUL, as `koyo container exec` reads it. None for no variable.
 */
function given(folder: string, env: Env): string | undefined {
  const variables = Object.entries(env);
  if (variables.length === 0) {
    return undefined;
  }
  const file = join(folder, `koyo-environment-${randomUUID()}`);
  const text = variables.map(([name, value]) => `${name}=${value}\0`).join("");
  writeFileSync(file, text, { mode: 0o600, flag: "wx" });
  return file;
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

/** The real path of the container's folder, as `pwd -P` prints it there. */
async function realPath(at: Reach): Promise<string> {
  const what = "Reading a folder's real path";
  const real = await succeeded(at, { what, text: "pwd -P", args: [] });
  return real.toString("utf8").replace(/\n$/u, "");
}

/** Up to `ATTACHMENT_PIECE_BYTES` of the file at `path` in the container, from byte `offset`. */
async function readAt(at: Reach, path: string, offset: number): Promise<ReadPiece> {
  const what = "Reading a piece of a file";
  const args = [path, String(offset), String(ATTACHMENT_PIECE_BYTES)];
  const sized = await succeeded(at, { what, text: READ_AT, args });
  const line = sized.indexOf("\n");
  const size = line < 0 ? "" : sized.subarray(0, line).toString("utf8");
  if (!SIZE_LINE.test(size)) {
    throw new Error(`A container's \`stat\` printed ${JSON.stringify(size)} for a size.`);
  }
  const bytes = sized.subarray(line + 1);
  return { data: bytes.toString("base64"), end: offset + bytes.length >= Number(size) };
}

/** The files at each of `names` in the container's folder `folder`, by their paths from it. */
async function list(at: Reach, folder: string, names: readonly string[]): Promise<string[]> {
  const what = "Listing files";
  const listed = await succeeded(at, { what, text: LIST, args: [folder, ...names] });
  return listed.toString("utf8").split("\0").filter((path) => path !== "").map((path) => {
    return path.replace(/^\.\//u, "");
  });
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
