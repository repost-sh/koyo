import { buffer } from "node:stream/consumers";

import { type ExitStatus, Group, type ProcessOptions } from "../providers/shared/spawn";

/** How long a program run for a file of a container's may take. */
const RUN_MS = 30_000;

/** How a program run to its end ended, and what it printed. */
export interface Ran {
  readonly status: ExitStatus;
  readonly stdout: Buffer;
  readonly stderr: string;
}

/**
 * Runs what `options` says to its end, in a group of its own, with `input` on its stdin, and
 * gives what it printed; a run that takes longer than 30 s is killed. `what` names it in the log.
 */
export async function ran(
  options: ProcessOptions,
  input: string | Uint8Array,
  what: string,
): Promise<Ran> {
  let stderr = "";
  const group = Group.start(options, (text) => {
    stderr += text;
  }, what);
  group.stdin.on("error", () => {});
  group.stdin.end(input);
  const timer = setTimeout(() => {
    group.kill();
  }, RUN_MS);
  const printed = buffer(group.stdout);
  try {
    const status = await group.exited;
    if (status.error !== null) {
      printed.catch(() => {});
      return { status, stdout: Buffer.alloc(0), stderr };
    }
    return { status, stdout: await printed, stderr };
  } finally {
    clearTimeout(timer);
  }
}

/** Why `run` of `what` failed, as an error to throw. */
export function failure(what: string, run: Ran): Error {
  const { code, signal, error } = run.status;
  if (error !== null) {
    return new Error(`${what} couldn't start: ${error.message}`);
  }
  const how = signal ?? `exit status ${String(code)}`;
  const said = run.stderr.trim();
  return new Error(said === "" ? `${what} failed (${how}).` : `${what} failed (${how}): ${said}`);
}
