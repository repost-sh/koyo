import { errorMessage, log } from "../../log";
import type { Catalog, Command, ProviderStatus } from "../../protocol/methods";
import type { Mode, ProviderId } from "../../protocol/model";
import { HostError } from "../../protocol/wire";
import {
  type CliChat,
  cliEnv,
  type CliReport,
  type Koyo,
  type ProviderCli,
  refused,
} from "../cli";
import {
  type Capabilities,
  type ChatView,
  type Config,
  DEFAULT_CONFIG,
  type FileChanges,
  type Provider,
  type ProviderReport,
  providerReport,
  type ProviderSession,
  type SessionSink,
  type SessionSpec,
} from "../provider";
import {
  type Env,
  isExecutable,
  loginEnvironment,
  output,
  Versions,
} from "../shared/environment";
import { catalogFromAcp } from "./mapping";
import { AcpProbeCache, type AcpProbeOutcome, probeAcp } from "./probe";
import type { AcpTransport } from "./rpc";
import type { AcpMcpServer, Meta } from "./schema";
import { type AcpLaunch, AcpSession, type AcpSessionDeps } from "./session";

const EMPTY_CATALOG: Catalog = { models: [], commands: [], defaultMode: null, defaultModel: null };
const DEFAULT_STOP_MS = 10_000;
/** How long a command of the CLI's own that sets Koyo up in it, or says whether it is, may take. */
const SETUP_MS = 30_000;
const sharedVersions = new Versions();

type CatalogBody = Omit<Catalog, "commands">;

/** External dependencies injectable into any `AcpProvider` for unit tests or host sharing. */
export interface AcpProviderDeps {
  readonly environment?: () => Promise<Env>;
  readonly find?: (setting: string | null, env: Env) => string | undefined;
  readonly version?: (executable: string, env: Env) => Promise<string | null>;
  /** Runs the CLI's own command with `args` and gives what it prints, as its setup does. */
  readonly run?: (executable: string, args: readonly string[], env: Env) => Promise<string>;
  readonly transport?: ((launch: AcpLaunch, cwd: string) => AcpTransport) | undefined;
  readonly stopMs?: number;
}

/** A provider's own CLI where it was found: `run` runs it with `args` and gives what it prints. */
export interface CliBin {
  readonly executable: string;
  readonly env: Env;
  readonly run: (args: readonly string[]) => Promise<string>;
}

/**
 * How a provider that also has a CLI of its own runs a chat in it. The CLI takes Koyo's tools
 * and instructions from what's installed in it, which is its setup.
 */
export interface AcpCli {
  /** Why it can't under Koyo's settings, if it can't. */
  readonly refusal: (config: Config) => string | null;
  /** The arguments that have it go on in `conversation`. */
  readonly resume: (conversation: string) => string[];
  /** The arguments that have it start with `text` as the person's first message. */
  readonly ask: (text: string) => string[];
  /** Koyo's own arguments, naming the files in the folder `files`. */
  readonly adds: (files: string) => string[];
  /** What the person's settings come to as its arguments, after Koyo's. */
  readonly own: (config: Config) => string[];
  /** Writes the files `adds` names, and brings its setup, if it's done, up to the chat's Koyo. */
  readonly prepare: (chat: CliChat, bin: CliBin) => Promise<void>;
  readonly report: (
    event: string,
    payload: unknown,
    config: Config,
    mode: Mode | null,
  ) => CliReport;
  /** Whether Koyo is set up in the CLI. */
  readonly isSetUp: (bin: CliBin) => Promise<boolean>;
  /** Sets Koyo up in it as `koyo` has it, from the folder `files`, or takes it out. */
  readonly setUp: (on: boolean, koyo: Koyo, files: string, bin: CliBin) => Promise<void>;
  /** What Koyo adds to its instructions once it's set up. */
  readonly instructions: (config: Config) => string | null;
}

/** Vendor-specific hooks and metadata defining an ACP-backed `Provider`. */
export interface AcpProviderSpec {
  readonly id: ProviderId;
  readonly name: string;
  readonly capabilities: Capabilities;
  readonly installCommand: string;
  readonly signInCommand: string;
  readonly missingLaunchMessage: string;
  readonly suspendedUrl: string | null;
  readonly defaultFind: (setting: string | null, env: Env) => string | undefined;
  readonly configPath: (config: Config) => string | null;
  readonly args: () => readonly string[];
  readonly authMethodId?: () => string | null;
  readonly onConfig?: (config: Config) => boolean;
  readonly cacheScope?: () => string;
  readonly prepare?: (env: Env) => Promise<void>;
  readonly onMeta?: (meta: Meta) => void;
  readonly account?: () => ProviderStatus["account"];
  readonly readyMessage?: (version: string | null) => string | null;
  readonly sessionHooks?: Pick<
    AcpSessionDeps,
    "supportsSteering" | "sessionMeta" | "extractLimits" | "isInteraction" | "optionWarning"
  >;
  /** What Koyo adds to the instructions of a session; a provider it adds none to has none. */
  readonly instructions?: (config: Config) => string;
  /** Its own CLI as a chat; a provider without one runs its chats in Koyo's chat view only. */
  readonly cli?: AcpCli;
}

interface FoundBin {
  readonly executable: string;
  readonly env: Env;
}

/** Builds the stdio `koyo mcp` server entry when Koyo tools are enabled for `spec`. */
export function koyoMcpServers(spec: SessionSpec): AcpMcpServer[] {
  if (spec.koyoTools === null) {
    return [];
  }
  return [{
    name: "koyo",
    command: spec.koyoTools,
    args: ["mcp"],
    env: [{ name: "KOYO_CHAT", value: spec.threadId }],
  }];
}

/** Shared `Provider` implementation for ACP v1 CLIs (`agy acp`, `gemini --acp`). */
export class AcpProvider implements Provider, ChatView {
  /** Its chats run in Koyo's chat view, which it runs itself. */
  readonly chatView: ChatView = this;
  readonly id: ProviderId;
  readonly capabilities: Capabilities;
  readonly clientMintsSessionId = false;
  readonly cli?: ProviderCli;

  readonly #spec: AcpProviderSpec;
  readonly #envFn: () => Promise<Env>;
  readonly #findFn: (setting: string | null, env: Env) => string | undefined;
  readonly #customFind: boolean;
  readonly #versionFn: (executable: string, env: Env) => Promise<string | null>;
  readonly #runFn: (executable: string, args: readonly string[], env: Env) => Promise<string>;
  readonly #transport: ((launch: AcpLaunch, cwd: string) => AcpTransport) | undefined;
  readonly #stopMs: number;
  readonly #probes = new AcpProbeCache();
  readonly #catalogs = new Map<string, CatalogBody>();
  readonly #commands = new Map<string, Command[]>();
  #env: Promise<Env> | undefined;
  #config: Config = DEFAULT_CONFIG;
  #path: string | null = null;
  #cachedExecutable: string | undefined;

  constructor(spec: AcpProviderSpec, deps: AcpProviderDeps = {}) {
    this.id = spec.id;
    this.capabilities = spec.capabilities;
    this.#spec = spec;
    this.#envFn = deps.environment ?? loginEnvironment;
    this.#customFind = deps.find !== undefined;
    this.#findFn = deps.find ?? spec.defaultFind;
    this.#versionFn = deps.version ?? (async (exe, env) => await sharedVersions.of(exe, env));
    this.#runFn = deps.run
      ?? (async (exe, args, env) => await output(exe, args, { env, timeoutMs: SETUP_MS }));
    this.#transport = deps.transport;
    this.#stopMs = deps.stopMs ?? DEFAULT_STOP_MS;
    if (spec.cli !== undefined) {
      this.cli = this.#cliOf(spec.cli);
    }
  }

  setConfig(config: Config): void {
    const nextPath = this.#spec.configPath(config);
    const pathChanged = this.#path !== nextPath;
    const extraChanged = this.#spec.onConfig?.(config) === true;
    this.#config = config;
    this.#path = nextPath;
    if (pathChanged || extraChanged) {
      this.#cachedExecutable = undefined;
      this.#probes.clear();
      this.#catalogs.clear();
      this.#commands.clear();
    }
  }

  async status(refresh: boolean): Promise<ProviderReport> {
    const found = await this.#find(refresh);
    if (found === undefined) {
      return this.#report("missing", { message: `${this.#spec.name} isn't installed.` });
    }
    try {
      const outcome = await this.#probe(found, process.cwd(), refresh);
      return await this.#reportOf(found, outcome);
    } catch (error) {
      log.warn(`${this.#spec.name} status couldn't be read`, error);
      return this.#report("error", {
        executable: found.executable,
        version: await this.#versionFn(found.executable, found.env),
        authMethod: this.#spec.authMethodId?.() ?? null,
        message: errorMessage(error),
      });
    }
  }

  async catalog(cwd: string, withCommands = true): Promise<Catalog> {
    const cached = this.#catalogs.get(cwd);
    if (cached !== undefined && (!withCommands || this.#commands.has(cwd))) {
      return { ...cached, commands: this.#commands.get(cwd) ?? [] };
    }
    const found = await this.#find(false);
    if (found === undefined) {
      return EMPTY_CATALOG;
    }
    const key = this.#cacheKey(found);
    if (this.#probes.isSignedOut(key)) {
      return EMPTY_CATALOG;
    }
    const outcome = await this.#probe(found, cwd, withCommands && !this.#commands.has(cwd));
    if (outcome.kind === "signed_out") {
      return EMPTY_CATALOG;
    }
    const { commands: _ignored, ...body } = catalogFromAcp({
      configOptions: outcome.session.configOptions,
      legacyModels: outcome.session.models,
    });
    this.#catalogs.set(cwd, body);
    return { ...body, commands: this.#commands.get(cwd) ?? outcome.commands };
  }

  open(spec: SessionSpec, sink: SessionSink): ProviderSession {
    return new AcpSession(spec, sink, {
      providerId: this.id,
      providerName: this.#spec.name,
      suspendedUrl: this.#spec.suspendedUrl,
      stopMs: this.#stopMs,
      launch: async (opening) => await this.#launchForSession(opening),
      ...this.#spec.sessionHooks,
      onCatalog: (cwd, catalog) => {
        const { commands: _ignored, ...body } = catalog;
        this.#catalogs.set(cwd, body);
      },
      onCommands: (cwd, commands) => {
        this.#commands.set(cwd, commands);
      },
      ...(this.#spec.onMeta === undefined ? {} : { onMeta: this.#spec.onMeta }),
    });
  }

  async entryBefore(): Promise<string | null> {
    return await Promise.reject(this.#unsupported("rewinding conversations"));
  }

  async filesAt(): Promise<FileChanges | null> {
    return await Promise.reject(this.#unsupported("restoring files"));
  }

  async restoreFiles(): Promise<void> {
    await Promise.reject(this.#unsupported("restoring files"));
  }

  async title(): Promise<string | undefined> {
    await Promise.resolve();
    return undefined;
  }

  instructions(): string | null {
    return this.#spec.instructions?.(this.#config) ?? null;
  }

  /** The provider's own CLI as a chat, as `cli` runs one. */
  #cliOf(cli: AcpCli): ProviderCli {
    const found = async (): Promise<CliBin | string> => {
      const bin = cli.refusal(this.#config) ?? await this.#find(false)
        ?? this.#spec.missingLaunchMessage;
      return typeof bin === "string"
        ? bin
        : { ...bin, run: async (args) => await this.#runFn(bin.executable, args, bin.env) };
    };
    return {
      status: async (files) => {
        const bin = await found();
        if (typeof bin === "string") {
          return null;
        }
        const command = {
          program: bin.executable,
          adds: cli.adds(files),
          arguments: cli.own(this.#config),
          marksTitle: false,
          takesChoices: true,
        };
        const done = await cli.isSetUp(bin);
        return done
          ? { ...command, setup: "done", instructions: cli.instructions(this.#config) }
          : { ...command, setup: "needed", instructions: null };
      },
      launch: async (chat) => {
        const bin = await found();
        if (typeof bin === "string") {
          return refused(bin);
        }
        await cli.prepare(chat, bin);
        return {
          state: "ready",
          program: bin.executable,
          args: [
            ...(chat.conversation === null ? [] : cli.resume(chat.conversation)),
            ...cli.adds(chat.files),
            ...cli.own(this.#config),
            ...(chat.ask === null ? [] : cli.ask(chat.ask)),
          ],
          env: cliEnv(bin.env, this.#config, this.id),
        };
      },
      report: (event, payload, mode) => cli.report(event, payload, this.#config, mode),
      setup: async (on, koyo, files) => {
        const bin = await found();
        if (typeof bin === "string") {
          throw new HostError("provider_unavailable", bin);
        }
        await cli.setUp(on, koyo, files, bin);
      },
    };
  }

  async #environment(): Promise<Env> {
    this.#env ??= this.#envFn();
    return await this.#env;
  }

  async #find(refresh: boolean): Promise<FoundBin | undefined> {
    const env = await this.#environment();
    if (!refresh && this.#cachedExecutable !== undefined) {
      if (this.#customFind || isExecutable(this.#cachedExecutable)) {
        return { executable: this.#cachedExecutable, env };
      }
      this.#cachedExecutable = undefined;
    }
    const executable = this.#findFn(this.#path, env);
    this.#cachedExecutable = executable;
    return executable === undefined ? undefined : { executable, env };
  }

  #cacheKey(found: FoundBin): string {
    const scope = this.#spec.cacheScope?.() ?? "";
    return `${found.executable}\0${scope}`;
  }

  async #probe(found: FoundBin, cwd: string, refresh: boolean): Promise<AcpProbeOutcome> {
    return await this.#probes.get(
      this.#cacheKey(found),
      cwd,
      refresh,
      async () => await this.#runProbe(found, cwd),
    );
  }

  async #runProbe(found: FoundBin, cwd: string): Promise<AcpProbeOutcome> {
    const launch = await this.#buildLaunch(found, cwd, []);
    const outcome = await probeAcp(launch, cwd, {
      label: this.#spec.name,
      onMeta: this.#spec.onMeta,
    });
    if (outcome.kind === "ready") {
      this.#commands.set(cwd, outcome.commands);
    }
    return outcome;
  }

  async #launchForSession(spec: SessionSpec): Promise<AcpLaunch> {
    const found = await this.#find(false);
    if (found === undefined) {
      throw new Error(this.#spec.missingLaunchMessage);
    }
    return await this.#buildLaunch(found, spec.cwd, koyoMcpServers(spec));
  }

  async #buildLaunch(
    found: FoundBin,
    cwd: string,
    mcpServers: readonly AcpMcpServer[],
  ): Promise<AcpLaunch> {
    await this.#spec.prepare?.(found.env);
    const base: AcpLaunch = {
      command: found.executable,
      args: this.#spec.args(),
      env: found.env,
      authMethodId: this.#spec.authMethodId?.() ?? null,
      mcpServers,
    };
    const factory = this.#transport;
    return factory === undefined ? base : { ...base, transport: () => factory(base, cwd) };
  }

  async #reportOf(found: FoundBin, outcome: AcpProbeOutcome): Promise<ProviderReport> {
    const version = outcome.init.agentInfo?.version
      ?? await this.#versionFn(found.executable, found.env);
    const authMethod = this.#spec.authMethodId?.() ?? outcome.init.authMethods?.[0]?.id ?? null;
    if (outcome.kind === "signed_out") {
      return this.#report("signed_out", {
        executable: found.executable,
        version,
        authMethod,
        message: `Sign in to ${this.#spec.name}.`,
      });
    }
    return this.#report("ready", {
      executable: found.executable,
      version,
      account: this.#spec.account?.() ?? null,
      authMethod,
      message: this.#spec.readyMessage?.(version) ?? null,
    });
  }

  #report(
    state: ProviderReport["state"],
    fields: Partial<Omit<ProviderReport, "provider" | "name" | "state">>,
  ): ProviderReport {
    return providerReport({
      provider: this.id,
      name: this.#spec.name,
      state,
      installCommand: this.#spec.installCommand,
      signInCommand: this.#spec.signInCommand,
      ...fields,
    });
  }

  #unsupported(action: string): HostError {
    return new HostError("conflict", `${this.#spec.name} doesn't support ${action}.`);
  }
}
