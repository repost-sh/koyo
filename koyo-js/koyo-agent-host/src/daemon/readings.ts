import { readFileSync, renameSync, writeFileSync } from "node:fs";

import { z } from "zod";

import { errorMessage, log } from "../log";
import type { AccountLimits, LimitWindow, Time } from "../protocol/model";

/** A window of a reading: the fraction used, and when it resets, in seconds since the epoch. */
const Window = z.object({ utilization: z.number(), resetsAt: z.number() });
type Window = z.infer<typeof Window>;

/**
 * An account's usage reading as the pool's records hold one (`koyo_accounts::pool::PoolUsage`):
 * the windows a chat's reply said, and when the host heard them, in seconds since the epoch.
 */
const Reading = z.object({
  measuredAt: z.number(),
  fiveHour: Window.nullable(),
  sevenDay: Window.nullable(),
  sevenDayOverageIncluded: Window.nullable(),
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

  /** A chat's reply said `limits`, heard `at`: of an account, its newest reading, kept at once. */
  heard(limits: AccountLimits, at: Time): void {
    if (limits.account === null) {
      return;
    }
    this.#kept.set(limits.account, {
      measuredAt: Date.parse(at) / 1000,
      fiveHour: window(limits.fiveHour),
      sevenDay: window(limits.sevenDay),
      sevenDayOverageIncluded: window(limits.sevenDayOverageIncluded),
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

function window(limit: LimitWindow | null): Window | null {
  return limit === null
    ? null
    : { utilization: limit.utilization, resetsAt: Date.parse(limit.resetsAt) / 1000 };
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
