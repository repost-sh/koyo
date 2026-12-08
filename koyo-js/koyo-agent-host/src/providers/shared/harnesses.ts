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

/** What `koyo harnesses` prints: the harness, `null` where it's nowhere, and where it looked. */
const Printed = z.object({
  found: z.object({
    executable: z.string().min(1),
    version: z.string().nullable(),
  }).nullable(),
  sought: z.array(z.string()),
});

/** How long a lookup may take: the harness's `--version`'s 10 s, and some. */
const LOOKUP_MS = 20_000;

/** Asks Koyo's program where harness `id` is, under the login environment `env`. */
export type Ask = (id: HarnessId, env: Env) => Promise<string>;

/** An answer, and the files it was made of, as they were. */
interface Kept {
  /** The harness, or nothing where it's nowhere. */
  readonly harness: Harness | undefined;
  /**
   * The files the answer stands on: the one the harness's executable leads to, or every place it
   * was looked for where it's nowhere.
   */
  readonly files: readonly string[];
  readonly stamps: readonly (string | undefined)[];
  /** The files of the rule, as they were. */
  readonly rule: readonly (string | undefined)[];
}

/**
 * Where each harness is and its version, as Koyo's program finds them (`koyo harnesses`, the
 * rule in `koyo_daemon::harnesses`, which the gateway that installs them follows too:
 * docs/hosts.md 5.2): on a host, Koyo's own copy alone; on any other device, the person's. An
 * answer is kept until a file it stands on changes, or a file of the rule: Koyo's setting of where
 * the harness is, in `machine.json`, and the role the gateway keeps, with which this machine is a
 * host. For a harness found, it stands on the file its executable leads to, as an update in
 * place changes it; for one found nowhere, on every place it was looked for, as an install puts
 * it at one. One lookup of a harness runs at a time, which every caller meanwhile waits on.
 */
export class Harnesses {
  readonly #ask: Ask;
  readonly #rule: readonly string[];
  readonly #kept = new Map<HarnessId, Kept>();
  readonly #running = new Map<HarnessId, Promise<Harness | undefined>>();

  /** Asks with `ask`; `rule` are the files Koyo's program reads the rule from. */
  constructor(ask: Ask, rule: readonly string[]) {
    this.#ask = ask;
    this.#rule = rule;
  }

  /** Where `id` is, under the login environment `env`; nothing where it's nowhere. */
  async find(id: HarnessId, env: Env): Promise<Harness | undefined> {
    const kept = this.#kept.get(id);
    if (kept !== undefined && this.#holds(kept)) {
      return kept.harness;
    }
    this.#kept.delete(id);
    const running = this.#running.get(id);
    if (running !== undefined) {
      return await running;
    }
    const lookup = this.#look(id, env).finally(() => this.#running.delete(id));
    this.#running.set(id, lookup);
    return await lookup;
  }

  /** Whether `kept` still stands: the rule's files and every file it stands on as they were. */
  #holds(kept: Kept): boolean {
    return this.#rule.every((file, at) => stampOf(file) === kept.rule[at])
      && kept.files.every((file, at) => stampOf(file) === kept.stamps[at]);
  }

  async #look(id: HarnessId, env: Env): Promise<Harness | undefined> {
    const rule = this.#rule.map(stampOf);
    let printed: z.infer<typeof Printed>;
    try {
      printed = Printed.parse(JSON.parse(await this.#ask(id, env)));
    } catch (error) {
      log.warn(`Koyo couldn't look for ${id}: ${errorMessage(error)}`);
      return undefined;
    }
    const harness = printed.found ?? undefined;
    const files = harness === undefined ? printed.sought : [harness.executable];
    const stamps = files.map(stampOf);
    if (harness === undefined || stamps[0] !== undefined) {
      this.#kept.set(id, { harness, files, stamps, rule });
    }
    return harness;
  }
}

/**
 * The lookups of Koyo's program `koyo`, for the data folder `data`, whose `machine.json` is
 * `machine` and whose gateway keeps its role in `harnessRole`.
 */
export function koyoHarnesses(
  koyo: string,
  data: string,
  { machine, harnessRole }: { readonly machine: string; readonly harnessRole: string },
): Harnesses {
  return new Harnesses(
    async (id, env) => await output(koyo, ["harnesses", id, "--data", data], {
      env,
      timeoutMs: LOOKUP_MS,
    }),
    [machine, harnessRole],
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
