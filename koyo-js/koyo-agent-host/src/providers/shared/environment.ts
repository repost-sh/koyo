import { spawn } from "node:child_process";
import { accessSync, constants, statSync } from "node:fs";
import { homedir, userInfo } from "node:os";
import { delimiter, join } from "node:path";

import { log } from "../../log";
import { signalGroup } from "./spawn";

/** An environment as a provider CLI is given it, whole. */
export type Env = Readonly<Record<string, string>>;

/** How long the login shell may take to print its environment. */
const LOGIN_MS = 5_000;
/** How long `<cli> --version` may take. */
const VERSION_MS = 10_000;
/** The most a shell may print before it's taken as broken. */
const OUTPUT_LIMIT = 4 * 1024 * 1024;

/** Where binaries live that a bare `PATH` lacks, for when the login shell can't be read. */
const USUAL_PATH = [
  "/opt/homebrew/bin",
  "/usr/local/bin",
  "/usr/bin",
  "/bin",
  "/usr/sbin",
  "/sbin",
];

/**
 * What a parent agent session sets for the programs it runs. A host started from inside one
 * (a developer's terminal) would hand them on, and a spawned CLI would take itself for that
 * session's child (T3 adapter pitfall 43); none of them is a setting of the person's.
 */
const INHERITED = [
  "CLAUDECODE",
  "CLAUDE_CODE_ENTRYPOINT",
  "CLAUDE_CODE_SESSION_ID",
  "CLAUDE_CODE_CHILD_SESSION",
  "CLAUDE_CODE_SESSION_ATTENDED",
  "CLAUDE_CODE_BRIDGE_SESSION_ID",
  "CLAUDE_CODE_MESSAGING_SOCKET",
  "CLAUDE_CODE_MESSAGING_TOKEN",
  "CLAUDE_CODE_EXECPATH",
  "CLAUDE_CODE_PLUGIN_DIRS",
  "CLAUDE_AGENT_SDK_VERSION",
  "CLAUDE_EFFORT",
  "CLAUDE_PID",
];

/**
 * The login shell's environment, as `$SHELL -l -c 'env -0'` prints it: a login shell, not an
 * interactive one, whose rc files would print, prompt or hang. Without `$SHELL`, as a service
 * manager starts the host, the shell is the user's own, as the system has it. Failing that,
 * the host's own environment, with the usual places on its PATH.
 */
export async function loginEnvironment(base: NodeJS.ProcessEnv = process.env): Promise<Env> {
  try {
    const shell = base["SHELL"] ?? userInfo().shell;
    if (shell === null) {
      throw new Error("Neither $SHELL nor the system names the user's shell.");
    }
    const printed = await output(shell, ["-l", "-c", "env -0"], { env: base, timeoutMs: LOGIN_MS });
    const env = parseEnv(printed);
    if (env["PATH"] === undefined) {
      throw new Error("The login shell's environment has no PATH.");
    }
    return withoutSession(env);
  } catch (error) {
    log.warn("The login shell's environment couldn't be read; using the host's", error);
    return withoutSession(fallback(base));
  }
}

/** The variables `env -0` printed: each `NAME=value`, ended by a NUL. */
export function parseEnv(printed: string): Record<string, string> {
  const env: Record<string, string> = {};
  for (const entry of printed.split("\0")) {
    const equals = entry.indexOf("=");
    if (equals <= 0) {
      continue;
    }
    const name = entry.slice(0, equals).split("\n").at(-1) ?? "";
    if (/^[A-Za-z_][A-Za-z0-9_]*$/u.test(name)) {
      env[name] = entry.slice(equals + 1);
    }
  }
  return env;
}

/** The host's environment, with the usual places added to its PATH. */
function fallback(base: NodeJS.ProcessEnv): Record<string, string> {
  const env: Record<string, string> = {};
  for (const [name, value] of Object.entries(base)) {
    if (value !== undefined) {
      env[name] = value;
    }
  }
  env["PATH"] = [...new Set([...dirsOf(base["PATH"]), ...USUAL_PATH])].join(delimiter);
  return env;
}

/** The folders of a `PATH`, in order. */
export function dirsOf(path: string | undefined): string[] {
  return (path ?? "").split(delimiter).filter((dir) => dir !== "");
}

function withoutSession(env: Record<string, string>): Env {
  const kept = { ...env };
  for (const name of INHERITED) {
    Reflect.deleteProperty(kept, name);
  }
  return kept;
}

/** The person's home: the login environment's, which is the host's (HOME is never changed). */
export function homeOf(env: Env): string {
  return env["HOME"] ?? homedir();
}

/**
 * Where `binary` may be, in the order it's looked for: Koyo's setting, the login PATH, then
 * `extra` standard install paths.
 */
export function binaryCandidates(
  binary: string,
  setting: string | null,
  env: Env,
  extra: readonly string[],
): string[] {
  const onPath = dirsOf(env["PATH"]).map((dir) => join(dir, binary));
  return [...new Set([
    ...(setting === null ? [] : [setting]),
    ...onPath,
    ...extra,
  ])];
}

/** The first place `binary` is, as an executable file; `undefined` when it's nowhere. */
export function findExecutable(options: {
  readonly label: string;
  readonly binary: string;
  readonly setting: string | null;
  readonly env: Env;
  readonly extra: readonly string[];
}): string | undefined {
  const { label, binary, setting, env, extra } = options;
  const found = binaryCandidates(binary, setting, env, extra).find(isExecutable);
  if (setting !== null && found !== setting) {
    log.warn(`Koyo's ${label} path ${setting} isn't a program; looking where installers put it.`);
  }
  return found;
}

/** Whether `path` points to an existing executable regular file. */
export function isExecutable(path: string): boolean {
  try {
    accessSync(path, constants.X_OK);
    return statSync(path).isFile();
  } catch {
    return false;
  }
}

/** Each executable's version, read once (`<cli> --version`); a failed read is tried again. */
export class Versions {
  readonly #read = new Map<string, Promise<string | null>>();

  async of(path: string, env: Env): Promise<string | null> {
    const known = this.#read.get(path);
    if (known !== undefined) {
      return await known;
    }
    const reading = readVersion(path, env);
    this.#read.set(path, reading);
    const version = await reading;
    if (version === null) {
      this.#read.delete(path);
    }
    return version;
  }
}

async function readVersion(path: string, env: Env): Promise<string | null> {
  try {
    const printed = (await output(path, ["--version"], { env, timeoutMs: VERSION_MS })).trim();
    return /\d+\.\d+\.\d+\S*/u.exec(printed)?.[0] ?? (printed === "" ? null : printed);
  } catch (error) {
    log.warn(`Reading the version of ${path} failed`, error);
    return null;
  }
}

/**
 * What a program prints on stdout when it ends well, within `timeoutMs`. It runs in a process
 * group of its own, with nothing on stdin, so a timeout ends it and whatever it started.
 */
export async function output(
  command: string,
  args: readonly string[],
  run: { readonly env: NodeJS.ProcessEnv | Env; readonly timeoutMs: number },
): Promise<string> {
  const child = spawn(command, args, {
    env: run.env,
    stdio: ["ignore", "pipe", "ignore"],
    detached: true,
  });
  const done = Promise.withResolvers<string>();
  const chunks: Buffer[] = [];
  let size = 0;
  const timer = setTimeout(() => {
    endGroup(child.pid);
    done.reject(new Error(`${command} took longer than ${String(run.timeoutMs)} ms.`));
  }, run.timeoutMs);
  child.stdout.on("data", (chunk: Buffer) => {
    size += chunk.length;
    if (size > OUTPUT_LIMIT) {
      endGroup(child.pid);
      done.reject(new Error(`${command} printed more than it should.`));
      return;
    }
    chunks.push(chunk);
  });
  child.once("error", (error) => {
    done.reject(error);
  });
  child.once("close", (code) => {
    if (code === 0) {
      done.resolve(Buffer.concat(chunks).toString("utf8"));
    } else {
      done.reject(new Error(`${command} exited with ${String(code)}.`));
    }
  });
  try {
    return await done.promise;
  } finally {
    clearTimeout(timer);
  }
}

function endGroup(pid: number | undefined): void {
  if (pid !== undefined) {
    signalGroup(pid, "SIGKILL");
  }
}

/** Whether a semver-like `version` string is at least `major.minor.patch`. */
export function versionAtLeast(
  version: string | null | undefined,
  major: number,
  minor: number,
  patch: number,
): boolean {
  if (version === null || version === undefined) {
    return false;
  }
  const match = /(\d+)\.(\d+)\.(\d+)/u.exec(version);
  if (match === null) {
    return false;
  }
  const maj = Number.parseInt(match[1] ?? "0", 10);
  const min = Number.parseInt(match[2] ?? "0", 10);
  const pat = Number.parseInt(match[3] ?? "0", 10);
  if (maj !== major) {
    return maj > major;
  }
  if (min !== minor) {
    return min > minor;
  }
  return pat >= patch;
}
