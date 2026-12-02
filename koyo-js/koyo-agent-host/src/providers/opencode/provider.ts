import { join } from "node:path";

import type { CliStatus, Launch } from "../../protocol/cli";
import { type CliChat, cliEnv, type ProviderCli, refused } from "../cli";
import {
  type Config,
  DEFAULT_CONFIG,
  type Provider,
  type ProviderReport,
  providerReport,
} from "../provider";
import {
  type Env,
  findExecutable,
  homeOf,
  loginEnvironment,
  Versions,
} from "../shared/environment";
import { koyoCliInstructions } from "../shared/prompts";
import {
  CONFIG_ENV,
  newSession,
  OPENCODE,
  OPENCODE_ADDS,
  opencodeArgs,
  opencodeConfig,
  opencodeFiles,
  opencodeOwn,
  opencodeReport,
  writeOpencodeFiles,
} from "./cli";

export const OPENCODE_NAME = "OpenCode";
export const OPENCODE_INSTALL = "brew install opencode";
export const OPENCODE_SIGN_IN = "opencode auth login";
const MISSING_CLI_CHAT = "OpenCode isn't installed. Install it, then open the chat again.";
const UNREADABLE_CONFIG = `The ${CONFIG_ENV} your settings give OpenCode isn't JSON Koyo can add `
  + "its own to. Fix it in Settings > Chat, then open the chat again.";

/** What OpenCode needs from the machine, which tests give it their own of. */
export interface OpencodeDeps {
  /** The environment the CLI runs in, read once. */
  readonly environment: () => Promise<Env>;
  /** Where `opencode` is, Koyo's setting first. */
  readonly find: (setting: string | null, env: Env) => string | undefined;
  readonly version: (executable: string, env: Env) => Promise<string | null>;
}

const versions = new Versions();

/** Locates `opencode` via Koyo's setting, the login PATH, or where its installers put it. */
export function findOpencode(setting: string | null, env: Env): string | undefined {
  const home = homeOf(env);
  return findExecutable({
    label: OPENCODE_NAME,
    binary: OPENCODE,
    setting,
    env,
    extra: [
      "/opt/homebrew/bin/opencode",
      "/usr/local/bin/opencode",
      join(home, ".opencode", "bin", "opencode"),
      join(home, ".local", "bin", "opencode"),
      join(home, ".npm-global", "bin", "opencode"),
    ],
  });
}

const DEFAULTS: OpencodeDeps = {
  environment: async () => await loginEnvironment(),
  find: findOpencode,
  version: async (executable, env) => await versions.of(executable, env),
};

interface Found {
  readonly executable: string;
  readonly env: Env;
}

/**
 * OpenCode, whose chats run in its own CLI only, in one of Koyo's terminals: Koyo has no chat
 * view of its own for it. Each chat starts a server of its own, which takes Koyo's plugin,
 * tools and instructions from the configuration Koyo gives it.
 */
export class OpencodeProvider implements Provider {
  readonly id = OPENCODE;
  readonly chatView = null;
  readonly cli: ProviderCli = {
    status: async () => await this.#cliStatus(),
    launch: async (chat) => await this.#launchCli(chat),
    report: opencodeReport,
  };

  readonly #deps: OpencodeDeps;
  readonly #env: Promise<Env>;
  #config: Config = DEFAULT_CONFIG;

  constructor(deps: Partial<OpencodeDeps> = {}) {
    this.#deps = { ...DEFAULTS, ...deps };
    this.#env = this.#deps.environment();
  }

  setConfig(config: Config): void {
    this.#config = config;
  }

  async status(_refresh: boolean): Promise<ProviderReport> {
    const found = await this.#found();
    const named = {
      provider: OPENCODE,
      name: OPENCODE_NAME,
      installCommand: OPENCODE_INSTALL,
      signInCommand: OPENCODE_SIGN_IN,
    };
    if (found === undefined) {
      return providerReport({ ...named, state: "missing", message: "Install OpenCode." });
    }
    const version = await this.#deps.version(found.executable, found.env);
    return providerReport({ ...named, state: "ready", executable: found.executable, version });
  }

  async #cliStatus(): Promise<CliStatus | null> {
    const found = await this.#found();
    if (found === undefined) {
      return null;
    }
    return {
      program: found.executable,
      adds: [...OPENCODE_ADDS],
      arguments: opencodeOwn(this.#config),
      setup: null,
      instructions: koyoCliInstructions(this.#config),
      marksTitle: false,
      takesChoices: false,
    };
  }

  /**
   * Starts OpenCode itself as a chat, in the chat's conversation, or in a new one under an id
   * Koyo gives it, which the plugin's report of the person's first prompt keeps.
   */
  async #launchCli(chat: CliChat): Promise<Launch> {
    const found = await this.#found();
    if (found === undefined) {
      return refused(MISSING_CLI_CHAT);
    }
    const config = this.#config;
    const files = opencodeFiles(chat.files);
    const env = cliEnv(found.env, config, OPENCODE);
    const content = opencodeConfig(env[CONFIG_ENV], config, files, chat.koyo);
    if (content === null) {
      return refused(UNREADABLE_CONFIG);
    }
    await writeOpencodeFiles(files, config);
    return {
      state: "ready",
      program: found.executable,
      args: opencodeArgs(chat.conversation ?? newSession(), config, chat.ask),
      env: { ...env, [CONFIG_ENV]: content },
    };
  }

  async #found(): Promise<Found | undefined> {
    const env = await this.#env;
    const executable = this.#deps.find(this.#config.opencodePath, env);
    return executable === undefined ? undefined : { executable, env };
  }
}
