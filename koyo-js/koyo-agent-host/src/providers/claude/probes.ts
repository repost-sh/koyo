import type { SDKControlInitializeResponse, SlashCommand } from "@anthropic-ai/claude-agent-sdk";

import type { Places } from "../../place/place";
import type { Command } from "../../protocol/methods";
import type { Given } from "../shared/given";
import type { Harness } from "../shared/harnesses";
import { commands, probe } from "./catalog";
import type { Start } from "./session";

/** Where `claude` is and what it's started with now. */
export interface Found extends Harness {
  /**
   * What the gateway gives, which the CLI's answers about its account follow, read before the
   * environment: a switch between the two reads is told at the next turn, never missed.
   */
  readonly given: Given;
}

/**
 * What Claude Code said of itself: its initialize answer, the last it gave wherever it ran, and
 * the slash commands of each folder it ran in. A probe of it runs in a chat's folder only for
 * that folder's commands, and one there that fails says nothing of the CLI: the folder may be in
 * a container still being made (docs/cloud.md 4.2).
 */
export class ClaudeProbes {
  readonly #start: Start;
  readonly #places: Places;
  /** The CLI's initialize answers, by executable, version and what it signs in with. */
  readonly #inits = new Map<string, Promise<SDKControlInitializeResponse>>();
  /** The probes running, by the folder each runs in, which another probe there shares. */
  readonly #running = new Map<string, Promise<SDKControlInitializeResponse>>();
  /** The slash commands of each folder Claude ran in. */
  readonly #commands = new Map<string, Command[]>();

  constructor(start: Start, places: Places) {
    this.#start = start;
    this.#places = places;
  }

  /** The slash commands of the folder `cwd`, once Claude ran there. */
  commands(cwd: string): Command[] | undefined {
    return this.#commands.get(cwd);
  }

  /** A session of Claude's in `cwd` told the folder's slash commands, `list`. */
  told(cwd: string, list: readonly SlashCommand[]): void {
    this.#commands.set(cwd, commands(list));
  }

  /**
   * The CLI's initialize answer for `found`, signed in as it says: the last it gave, or else a
   * probe's in the host's own folder, never a chat's. A probe that fails there, where it always
   * can, says the CLI doesn't answer now, and what it last gave goes.
   */
  async init(found: Found, refresh: boolean): Promise<SDKControlInitializeResponse> {
    const known = refresh ? undefined : this.#inits.get(key(found));
    if (known !== undefined) {
      return await known;
    }
    try {
      return await this.probe(found, process.cwd());
    } catch (error) {
      this.#inits.delete(key(found));
      throw error;
    }
  }

  /** Probes the CLI in `cwd`, which tells that folder's slash commands, and the CLI's answer. */
  async probe(found: Found, cwd: string): Promise<SDKControlInitializeResponse> {
    const running = this.#running.get(cwd);
    if (running !== undefined) {
      return await running;
    }
    const place = this.#places.of(cwd);
    const probing = probe(this.#start, place, {
      executable: found.executable,
      env: place.environment(found.env),
      cwd,
    });
    this.#running.set(cwd, probing);
    try {
      const init = await probing;
      this.#inits.set(key(found), probing);
      this.#commands.set(cwd, commands(init.commands));
      return init;
    } finally {
      this.#running.delete(cwd);
    }
  }
}

/**
 * What a CLI's initialize answer is kept by: all that decides it, the account it tells included,
 * which the gateway says.
 */
function key(found: Found): string {
  const { vars, account } = found.given;
  return JSON.stringify([found.executable, found.version, vars, account]);
}
