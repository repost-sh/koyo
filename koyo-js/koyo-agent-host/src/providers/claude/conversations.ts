import { existsSync, readdirSync, rmSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";

import { z } from "zod";

import type { Conversations } from "../provider";
import { followed, linesOf, parsedJson } from "../shared/files";
import type { Given } from "../shared/given";

/** The longest name Claude gives a folder of conversations before it shortens it. */
const LONGEST = 200;

/** What an entry of a transcript says of the folder it was written in. */
const Placed = z.object({ cwd: z.string().min(1) });

/** The `CLAUDE_CONFIG_DIR` the host was started with, which a main machine's Claude keeps to. */
const STARTED_WITH = process.env["CLAUDE_CONFIG_DIR"];

/**
 * Where Claude keeps a conversation, under the configuration folder a Claude process is given
 * now (`claudeHome`): `<session>.jsonl`, its transcript, and the folder `<session>/` beside it,
 * which holds its subagents' transcripts and the tool results too long for the transcript, in
 * the folder Claude keeps the conversations of the session's working folder in (`deleteSession`
 * of the Agent SDK removes these two). Its file checkpoints stay where they are, as rewinding
 * files to before a move isn't offered (docs/hosts.md 5.1).
 */
export function claudeConversations(given: () => Given): Conversations {
  const folderOf = (cwd: string): string => join(claudeHome(given()), "projects", projectName(cwd));
  return {
    folder: folderOf,
    files: (id, cwd) => {
      const folder = folderOf(cwd);
      const transcript = `${id}.jsonl`;
      const beside = filesUnder(folder, id);
      return existsSync(join(folder, transcript)) ? [transcript, ...beside] : beside;
    },
    owns: (id, path) => {
      const [first, ...rest] = path.split("/");
      return isPlainName(id) && (rest.length === 0
        ? first === `${id}.jsonl`
        : first === id && rest.every(isPlainName));
    },
    remove: (id, cwd) => {
      const folder = folderOf(cwd);
      rmSync(join(folder, `${id}.jsonl`), { force: true });
      rmSync(join(folder, id), { recursive: true, force: true });
    },
  };
}

/**
 * Claude's configuration folder, where it keeps its conversations and its settings: the
 * `CLAUDE_CONFIG_DIR` a Claude process is `given` (on a host, Koyo's copy's: docs/hosts.md 5.2),
 * else the one the host was started with, else `.claude` in the home folder. The Agent SDK in
 * this process reads Claude's files where this process's `CLAUDE_CONFIG_DIR` says, the one
 * setting it takes for it, so that's made the folder given too, or the one the host was started
 * with where none is.
 */
export function claudeHome(given: Given): string {
  const folder = given.vars["CLAUDE_CONFIG_DIR"] ?? STARTED_WITH;
  if (folder === undefined) {
    delete process.env["CLAUDE_CONFIG_DIR"];
  } else {
    process.env["CLAUDE_CONFIG_DIR"] = folder;
  }
  return (folder ?? join(homedir(), ".claude")).normalize("NFC");
}

/**
 * What finds the folder Claude Code started a conversation in, among the folders Claude keeps
 * transcripts in as they are now, listed once for every conversation it's asked of: as the
 * conversation's transcript says, the working folder of its first entry that names one, which is
 * the folder Claude keeps the transcript for, as later ones name where the shell went since;
 * `null` when Claude keeps no transcript of it.
 */
export function claudeStartedIn(): (session: string) => string | null {
  const projects = join(startedHome(), "projects");
  const folders = existsSync(projects) ? readdirSync(projects) : [];
  return (session) => {
    const transcript = `${session}.jsonl`;
    const folder = folders.find((name) => existsSync(join(projects, name, transcript)));
    return folder === undefined ? null : firstCwd(join(projects, folder, transcript));
  };
}

/** The working folder of the first entry of the transcript at `path` that names one. */
function firstCwd(path: string): string | null {
  for (const line of linesOf(path)) {
    const placed = Placed.safeParse(parsedJson(line));
    if (placed.success) {
      return placed.data.cwd;
    }
  }
  return null;
}

/**
 * Claude's configuration folder as the host's own environment says, where an earlier build's
 * Claude kept its conversations: `CLAUDE_CONFIG_DIR`, or `.claude` in the home folder.
 */
function startedHome(): string {
  return (process.env["CLAUDE_CONFIG_DIR"] ?? join(homedir(), ".claude")).normalize("NFC");
}

/**
 * The name of the folder Claude keeps the conversations of `cwd` in, as the Agent SDK names it:
 * the folder's real path with every character but a letter or a digit made `-`, and past 200
 * characters, the first 200 and a hash of the path.
 */
function projectName(cwd: string): string {
  const path = realPath(cwd);
  const name = path.replaceAll(/[^a-zA-Z0-9]/gu, "-");
  return name.length <= LONGEST
    ? name
    : `${name.slice(0, LONGEST)}-${Math.abs(pathHash(path)).toString(36)}`;
}

/** `cwd` as the SDK names a folder after it: its real path, composed on a Mac. */
function realPath(cwd: string): string {
  const real = followed(resolve(cwd));
  return process.platform === "darwin" ? real.normalize("NFC") : real;
}

/**
 * The SDK's hash of a path it shortens: over its UTF-16 code units, 31 times the hash so far and
 * the unit, wrapped to 32 bits as JavaScript's integer arithmetic wraps it.
 */
function pathHash(path: string): number {
  let hash = 0;
  for (let index = 0; index < path.length; index += 1) {
    hash = Math.imul(Math.imul(hash, 31) + path.charCodeAt(index), 1);
  }
  return hash;
}

/** The files under `folder`/`name`, by their paths from `folder`, in order; none without it. */
function filesUnder(folder: string, name: string): string[] {
  if (!existsSync(join(folder, name))) {
    return [];
  }
  return readdirSync(join(folder, name), { withFileTypes: true }).flatMap((entry) => {
    const path = `${name}/${entry.name}`;
    if (entry.isDirectory()) {
      return filesUnder(folder, path);
    }
    return entry.isFile() ? [path] : [];
  }).toSorted(byName);
}

function byName(a: string, b: string): number {
  if (a === b) {
    return 0;
  }
  return a < b ? -1 : 1;
}

function isPlainName(name: string): boolean {
  return name !== "" && name !== "." && name !== ".." && !name.includes("/");
}
