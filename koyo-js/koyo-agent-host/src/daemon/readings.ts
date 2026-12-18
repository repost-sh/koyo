import { readFileSync, renameSync, writeFileSync } from "node:fs";

import { z } from "zod";

import { errorMessage, log } from "../log";
import type { AccountLimits, LimitWindow } from "../protocol/limits";
import type { Time } from "../protocol/model";

/** A window of a reading: the fraction used, and when it resets, in seconds since the epoch. */
const Window = z.object({ utilization: z.number(), resetsAt: z.number() });
type Window = z.infer<typeof Window>;

/**
 * A limit of some models alone, as a reading has it (`koyo_accounts::pool::Scope`): its id, its
 * window, and the names of the models the reply said count toward it.
 */
const Scope = Window.extend({ id: z.string(), models: z.array(z.string()) });

/**
 * An account's usage reading as the pool's records hold one (`koyo_accounts::pool::PoolUsage`):
 * the windows and the limits of some models alone a chat's reply said, and when the host heard
 * them, in seconds since the epoch.
 */
const Reading = z.object({
  measuredAt: z.number(),
  fiveHour: Window.nullable(),
  sevenDay: Window.nullable(),
  scopes: z.array(Scope),
});
type Reading = z.infer<typeof Reading>;

const Kept = z.record(z.string(), Reading);

/**
 * The newest usage reading the host heard of each of the pool's Claude accounts from its chats'
 * replies, stamped with when it heard it, kept by the account's email in a file of the host's
 * folder (`koyo_daemon::agent_host::readings_file`), written whole through a new file and a
 * rename. The gateway's process reads it as it changes and records each reading in the pool, so
 * every device shows it, whether or not a window watches the chat. A reply of a chat given no
 * account, which runs on the machine's own login, is no account's reading.
 */
export class Readings {
  readonly #file: string;
  readonly #kept: Map<string, Reading>;

  /** The readings kept at `file`, as the host starts. */
  constructor(file: string) {
    this.#file = file;
    this.#kept = new Map(Object.entries(kept(file)));
  }

  /**
   * A chat's reply said `limits`, heard `at`: of an account, its newest reading, kept at once, as
   * the reply said it, the limit of some models alone its use counted toward known of the model
   * that gave it, when that's known. The gateway keeps the names a reading doesn't say.
   */
  heard(limits: AccountLimits, at: Time): void {
    if (limits.account === null) {
      return;
    }
    const { claimed, model } = limits;
    this.#kept.set(limits.account, {
      measuredAt: Date.parse(at) / 1000,
      fiveHour: limits.fiveHour === null ? null : window(limits.fiveHour),
      sevenDay: limits.sevenDay === null ? null : window(limits.sevenDay),
      scopes: limits.scopes.map((scope) => ({
        id: scope.id,
        ...window(scope),
        models: scope.id === claimed && model !== null ? [model] : [],
      })),
    });
    const fresh = `${this.#file}.fresh`;
    try {
      writeFileSync(fresh, JSON.stringify(Object.fromEntries(this.#kept)));
      renameSync(fresh, this.#file);
    } catch (error) {
      log.warn(`The usage the chats heard can't be kept at ${this.#file}: ${errorMessage(error)}`);
    }
  }
}

/** A window a reply said as a reading keeps it. */
function window(limit: Omit<LimitWindow, "status">): Window {
  return { utilization: limit.utilization, resetsAt: Date.parse(limit.resetsAt) / 1000 };
}

/**
 * The readings the file at `path` keeps: none with no file there, nor where it can't be read,
 * which the log says, as the host runs on regardless.
 */
function kept(path: string): Record<string, Reading> {
  let text: string;
  try {
    text = readFileSync(path, "utf8");
  } catch (error) {
    if (!(error instanceof Error && "code" in error && error.code === "ENOENT")) {
      log.warn(`The usage the chats heard at ${path} can't be read: ${errorMessage(error)}`);
    }
    return {};
  }
  try {
    return Kept.parse(JSON.parse(text));
  } catch (error) {
    log.warn(`The usage the chats heard at ${path} isn't what Koyo writes: ${errorMessage(error)}`);
    return {};
  }
}
