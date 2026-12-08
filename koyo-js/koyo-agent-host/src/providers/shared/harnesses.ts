import { statSync } from "node:fs";

import { z } from "zod";

import { errorMessage, log } from "../../log";
import { type Env, output } from "./environment";

/** A harness Koyo's program finds, by the word it goes by there and here (`Harness::word`). */
export type HarnessId = "claude" | "antigravity" | "gemini" | "opencode";

/** A harness where Koyo's program found it, and its version, `null` when it printed none. */
export interface Harness {
  readonly executable: string;
  readonly version: string | null;
}

/** What `koyo harnesses` prints: the harness, or `null` where it's nowhere. */
const Printed = z.object({
  executable: z.string().min(1),
  version: z.string().nullable(),
}).nullable();

/** How long a lookup may take: the login shell's 5 s, then the harness's `--version`'s 10 s. */
const LOOKUP_MS = 20_000;

/** Asks Koyo's program where harness `id` is, under the login environment `env`. */
export type Ask = (id: HarnessId, env: Env) => Promise<string>;

/** A harness found, and the files its answer was made of, as they were. */
interface Kept {
  readonly harness: Harness;
  readonly executable: string;
  readonly machine: string | undefined;
}

/**
 * Where each harness is and its version, as Koyo's program finds them (`koyo harnesses`, the
 * rule in `koyo_daemon::harnesses`, which the gateway that installs them follows too:
 * docs/hosts.md 5.2). An answer is kept until the file its executable leads to changes, as an
 * update in place changes it, or Koyo's setting of where it is, in `machine.json`; a harness
 * found nowhere is asked for again at each lookup.
 */
export class Harnesses {
  readonly #ask: Ask;
  readonly #machine: string;
  readonly #kept = new Map<HarnessId, Kept>();

  /** Asks with `ask`; `machine` is the `machine.json` whose settings Koyo's program reads. */
  constructor(ask: Ask, machine: string) {
    this.#ask = ask;
    this.#machine = machine;
  }

  /** Where `id` is, under the login environment `env`; nothing where it's nowhere. */
  async find(id: HarnessId, env: Env): Promise<Harness | undefined> {
    const kept = this.#kept.get(id);
    if (kept !== undefined
      && kept.executable === stampOf(kept.harness.executable)
      && kept.machine === stampOf(this.#machine)) {
      return kept.harness;
    }
    this.#kept.delete(id);
    const machine = stampOf(this.#machine);
    let harness: Harness | null;
    try {
      harness = Printed.parse(JSON.parse(await this.#ask(id, env)));
    } catch (error) {
      log.warn(`Koyo couldn't look for ${id}: ${errorMessage(error)}`);
      return undefined;
    }
    if (harness === null) {
      return undefined;
    }
    const executable = stampOf(harness.executable);
    if (executable !== undefined) {
      this.#kept.set(id, { harness, executable, machine });
    }
    return harness;
  }
}

/** The lookups of Koyo's program `koyo`, for the data folder `data`. */
export function koyoHarnesses(koyo: string, data: string, machine: string): Harnesses {
  return new Harnesses(
    async (id, env) => await output(koyo, ["harnesses", id, "--data", data], {
      env,
      timeoutMs: LOOKUP_MS,
    }),
    machine,
  );
}

/**
 * What tells the file `path` leads to from another, and from itself changed: its device and
 * inode, its size and its modification time; nothing where there's none.
 */
function stampOf(path: string): string | undefined {
  try {
    const { dev, ino, size, mtimeNs } = statSync(path, { bigint: true });
    return [dev, ino, size, mtimeNs].map(String).join(":");
  } catch {
    return undefined;
  }
}
