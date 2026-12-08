import type { CliStatus, Launch } from "../../protocol/cli";
import { type CliChat, cliEnv, type ProviderCli, refused } from "../cli";
import {
  type Config,
  DEFAULT_CONFIG,
  type Provider,
  type ProviderReport,
  providerReport,
} from "../provider";
import { type Env, loginEnvironment } from "../shared/environment";
import type { Harness } from "../shared/harnesses";
import { koyoCliInstructions } from "../shared/prompts";
import { type ByWhose, whose } from "../shared/whose";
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
/** How OpenCode comes to be installed, by whose copy runs (docs/hosts.md 5.2). */
const INSTALL: ByWhose<string> = {
  /** The person's own, which they install. */
  person: "Install OpenCode.",
  /** Koyo's copy, on a host: Koyo puts it there, at the version its main machine has. */
  copy: "Koyo puts OpenCode here itself, at the version on the Mac this host was added from.",
};
/** What a chat is refused with while OpenCode is missing, by whose copy runs. */
const MISSING_CLI_CHAT: ByWhose<string> = {
  person: "OpenCode isn't installed. Install it, then open the chat again.",
  copy: "OpenCode isn't installed. Koyo puts it here itself, at the version on the Mac this host "
    + "was added from: open the chat again once it's here.",
};
const UNREADABLE_CONFIG = `The ${CONFIG_ENV} your settings give OpenCode isn't JSON Koyo can add `
  + "its own to. Fix it in Settings > Chat, then open the chat again.";

/** What OpenCode needs from the machine, which tests give it their own of. */
export interface OpencodeDeps {
  /** The environment the CLI runs in, read once. */
  readonly environment: () => Promise<Env>;
  /**
   * Whether this device is a host, where the OpenCode found is Koyo's copy, which Koyo puts there
   * (docs/hosts.md 5.2).
   */
  readonly onHost: boolean;
  /**
   * Where `opencode` is, its version and the environment it runs in now, under the login
   * environment `env` (`Harnesses`): on a host, Koyo's copy first on the `PATH`, with its own
   * folders.
   */
  readonly harness: (env: Env) => Promise<Harness | undefined>;
}

const DEFAULTS: Omit<OpencodeDeps, "onHost" | "harness"> = {
  environment: async () => await loginEnvironment(),
};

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

  constructor(deps: Partial<OpencodeDeps> & Pick<OpencodeDeps, "onHost" | "harness">) {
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
      const message = INSTALL[whose(this.#deps.onHost)];
      return providerReport({ ...named, state: "missing", message });
    }
    const { executable, version } = found;
    return providerReport({ ...named, state: "ready", executable, version });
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
      return refused(MISSING_CLI_CHAT[whose(this.#deps.onHost)]);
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

  /** Where `opencode` is, and what it's started with. */
  async #found(): Promise<Harness | undefined> {
    return await this.#deps.harness(await this.#env);
  }
}
