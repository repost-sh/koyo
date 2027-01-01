import { errorMessage, log } from "../../log";
import type { Place, Places } from "../../place/place";
import { HostError } from "../../protocol/errors";
import type { Catalog, Command, ProviderStatus } from "../../protocol/methods";
import type { Mode, ProviderId } from "../../protocol/model";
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
import { type Env, loginEnvironment, output } from "../shared/environment";
import type { Harness } from "../shared/harnesses";
import { type ByWhose, whose } from "../shared/whose";
import { runAcpFork } from "./handshake";
import { catalogFromAcp } from "./mapping";
import { koyoMcpServers } from "./mcp";
import { AcpProbeCache, type AcpProbeOutcome, probeAcp } from "./probe";
import type { AcpRpc, AcpTransport } from "./rpc";
import type { AcpMcpServer, InitializeResult, Meta } from "./schema";
import { type AcpLaunch, AcpSession, type AcpSessionHooks } from "./session";

export { koyoMcpServers } from "./mcp";

const EMPTY_CATALOG: Catalog = { models: [], commands: [], defaultMode: null, defaultModel: null };
const DEFAULT_STOP_MS = 10_000;
/** How long a command of the CLI's own that sets Koyo up in it, or says whether it is, may take. */
const SETUP_MS = 30_000;

type CatalogBody = Omit<Catalog, "commands">;

/** External dependencies injectable into any `AcpProvider` for unit tests or host sharing. */
export interface AcpProviderDeps {
  readonly environment?: () => Promise<Env>;
  /**
   * Whether this device is a host, where a CLI found is Koyo's copy, and where Koyo puts none it
   * can't keep at a version (docs/hosts.md 5.2).
   */
  readonly onHost: boolean;
  /**
   * Where its CLI is, its version and the environment it runs in now, under the login
   * environment `env` (`Harnesses`).
   */
  readonly harness: (env: Env) => Promise<Harness | undefined>;
  /** The place of each folder, where its CLI runs for a chat there. */
  readonly places: Places;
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
  readonly briefs?: boolean;
  readonly installCommand: string;
  readonly signInCommand: string;
  /** What its status says while its CLI is missing, by whose copy runs (docs/hosts.md 5.2). */
  readonly missing: ByWhose<string>;
  /** What a chat is refused with while its CLI is missing, likewise. */
  readonly missingLaunchMessage: ByWhose<string>;
  readonly suspendedUrl: string | null;
  readonly args: (spec?: SessionSpec) => readonly string[];
  readonly authMethodId?: () => string | null;
  readonly pickAuthMethod?: (init: InitializeResult) => string | null;
  readonly authenticateMeta?: Meta;
  readonly onConfig?: (config: Config) => boolean;
  readonly cacheScope?: () => string;
  readonly prepare?: (env: Env) => Promise<void>;
  readonly onMeta?: (meta: Meta) => void;
  readonly account?: () => ProviderStatus["account"];
  readonly readyMessage?: (version: string | null) => string | null;
  readonly forkSession?: ((
    rpc: AcpRpc,
    target: { readonly sessionId: string; readonly cwd: string },
  ) => Promise<string>) | undefined;
  readonly sessionHooks?: AcpSessionHooks;
  /** What Koyo adds to the instructions of a session; a provider it adds none to has none. */
  readonly instructions?: (config: Config) => string;
  /** Its own CLI as a chat; a provider without one runs its chats in Koyo's chat view only. */
  readonly cli?: AcpCli;
}

/** Shared `Provider` implementation for ACP v1 CLIs (`agy acp`, `gemini --acp`). */
export class AcpProvider implements Provider, ChatView {
  /** Its chats run in Koyo's chat view, which it runs itself. */
  readonly chatView: ChatView = this;
  readonly id: ProviderId;
  readonly capabilities: Capabilities;
  /** Whether its sessions append a chat's brief to the agent's system prompt. */
  readonly briefs: boolean;
  readonly clientMintsSessionId = false;
  readonly cli?: ProviderCli;

  readonly #spec: AcpProviderSpec;
  readonly #envFn: () => Promise<Env>;
  readonly #harnessFn: (env: Env) => Promise<Harness | undefined>;
  readonly #onHost: boolean;
  readonly #places: Places;
  readonly #runFn: (executable: string, args: readonly string[], env: Env) => Promise<string>;
  readonly #transport: ((launch: AcpLaunch, cwd: string) => AcpTransport) | undefined;
  readonly #stopMs: number;
  readonly #probes = new AcpProbeCache();
  readonly #catalogs = new Map<string, CatalogBody>();
  readonly #commands = new Map<string, Command[]>();
  readonly #commandsProbed = new Set<string>();
  #env: Promise<Env> | undefined;
  #config: Config = DEFAULT_CONFIG;
  /** Where its CLI was last found, whose probes, catalogs and commands are kept. */
  #executable: string | undefined;

  constructor(spec: AcpProviderSpec, deps: AcpProviderDeps) {
    this.id = spec.id;
    this.capabilities = spec.capabilities;
    this.briefs = spec.briefs === true;
    this.#spec = spec;
    this.#envFn = deps.environment ?? loginEnvironment;
    this.#harnessFn = deps.harness;
    this.#onHost = deps.onHost;
    this.#places = deps.places;
    this.#runFn = deps.run
      ?? (async (exe, args, env) => await output(exe, args, { env, timeoutMs: SETUP_MS }));
    this.#transport = deps.transport;
    this.#stopMs = deps.stopMs ?? DEFAULT_STOP_MS;
    if (spec.cli !== undefined) {
      this.cli = this.#cliOf(spec.cli);
    }
  }

  setConfig(config: Config): void {
    const changed = this.#spec.onConfig?.(config) === true;
    this.#config = config;
    if (changed) {
      this.#forget();
    }
  }

  /** Forgets what its CLI said: its probes, catalogs and commands. */
  #forget(): void {
    this.#probes.clear();
    this.#catalogs.clear();
    this.#commands.clear();
    this.#commandsProbed.clear();
  }

  async status(refresh: boolean): Promise<ProviderReport> {
    const found = await this.#find();
    if (found === undefined) {
      return this.#report("missing", { message: this.#spec.missing[whose(this.#onHost)] });
    }
    try {
      const outcome = await this.#probe(found, process.cwd(), refresh, false);
      return this.#reportOf(found, outcome);
    } catch (error) {
      log.warn(`${this.#spec.name} status couldn't be read`, error);
      return this.#report("error", {
        executable: found.executable,
        version: found.version,
        authMethod: this.#spec.authMethodId?.() ?? null,
        message: errorMessage(error),
      });
    }
  }

  /**
   * What it offers in `cwd`: its models, from its probe there for the folder's commands, or else
   * from what it said wherever it ran, as without `withCommands` it never runs in `cwd`, which
   * may be in a container still being made (docs/cloud.md 4.2); its commands, what's known of
   * them.
   */
  async catalog(cwd: string, withCommands = true): Promise<Catalog> {
    const cached = this.#catalogs.get(cwd);
    const hasCommands = this.#commandsProbed.has(cwd) || (this.#commands.get(cwd)?.length ?? 0) > 0;
    if (cached !== undefined && (!withCommands || hasCommands)) {
      return { ...cached, commands: this.#commands.get(cwd) ?? [] };
    }
    const found = await this.#find();
    if (found === undefined) {
      return EMPTY_CATALOG;
    }
    const key = this.#cacheKey(found);
    if (this.#probes.isSignedOut(key)) {
      return EMPTY_CATALOG;
    }
    const outcome = withCommands && !hasCommands
      ? await this.#probe(found, cwd, true, true)
      : await this.#probe(found, process.cwd(), false, false);
    if (outcome.kind === "signed_out") {
      return EMPTY_CATALOG;
    }
    const { commands: _ignored, ...body } = catalogFromAcp({
      configOptions: outcome.session.configOptions,
      legacyModels: outcome.session.models,
      availableModes: outcome.session.modes?.availableModes?.map((mode) => mode.id),
    }, this.#spec.sessionHooks?.mapCatalog);
    this.#catalogs.set(cwd, body);
    return { ...body, commands: this.#commands.get(cwd) ?? [] };
  }

  open(spec: SessionSpec, sink: SessionSink): ProviderSession {
    const place = this.#places.of(spec.cwd);
    return new AcpSession(spec, sink, {
      providerId: this.id,
      providerName: this.#spec.name,
      suspendedUrl: this.#spec.suspendedUrl,
      stopMs: this.#stopMs,
      place,
      launch: async (opening) => await this.#launchForSession(opening, place),
      needsReopen: (before, after) =>
        !Bun.deepEquals(this.#spec.args(before), this.#spec.args(after)),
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

  async fork(sessionId: string, cwd: string): Promise<string> {
    if (!this.capabilities.fork) {
      throw this.#unsupported("forking conversations");
    }
    const found = await this.#find();
    if (found === undefined) {
      throw new HostError(
        "provider_unavailable",
        this.#spec.missingLaunchMessage[whose(this.#onHost)],
      );
    }
    const place = this.#places.of(cwd);
    const launch = await this.#buildLaunch(found, { cwd, place }, []);
    return await runAcpFork(launch, {
      sessionId,
      cwd,
      place,
      label: this.#spec.name,
      forkSession: this.#spec.forkSession,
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
      const bin = cli.refusal(this.#config) ?? await this.#find()
        ?? this.#spec.missingLaunchMessage[whose(this.#onHost)];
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

  /**
   * Where its CLI is now, and what it's started with; what it said is forgotten when that's
   * another than before.
   */
  async #find(): Promise<Harness | undefined> {
    const harness = await this.#harnessFn(await this.#environment());
    if (harness?.executable !== this.#executable) {
      this.#executable = harness?.executable;
      this.#forget();
    }
    return harness;
  }

  #cacheKey(found: Harness): string {
    const scope = this.#spec.cacheScope?.() ?? "";
    return `${found.executable}\0${scope}`;
  }

  async #probe(
    found: Harness,
    cwd: string,
    refresh: boolean,
    withCommands: boolean,
  ): Promise<AcpProbeOutcome> {
    return await this.#probes.get(this.#cacheKey(found), cwd, refresh, async () => {
      const place = this.#places.of(cwd);
      const launch = await this.#buildLaunch(found, { cwd, place }, []);
      const outcome = await probeAcp(launch, cwd, {
        label: this.#spec.name,
        place,
        onMeta: this.#spec.onMeta,
        fetchCommands: this.#spec.sessionHooks?.fetchCommands,
        withCommands,
      });
      if (outcome.kind === "ready") {
        if (withCommands) {
          this.#commandsProbed.add(cwd);
        }
        if (outcome.commands.length > 0) {
          this.#commands.set(cwd, outcome.commands);
        }
      }
      return outcome;
    });
  }

  /** How a session of `spec`'s, in `place`, starts its CLI now. */
  async #launchForSession(spec: SessionSpec, place: Place): Promise<AcpLaunch> {
    const found = await this.#find();
    if (found === undefined) {
      throw new Error(this.#spec.missingLaunchMessage[whose(this.#onHost)]);
    }
    return await this.#buildLaunch(found, { cwd: spec.cwd, place }, koyoMcpServers(spec), spec);
  }

  /** How its CLI starts in folder `at.cwd`, whose place is `at.place`. */
  async #buildLaunch(
    found: Harness,
    at: { readonly cwd: string; readonly place: Place },
    mcpServers: readonly AcpMcpServer[],
    spec?: SessionSpec,
  ): Promise<AcpLaunch> {
    const { cwd, place } = at;
    await this.#spec.prepare?.(found.env);
    const base: AcpLaunch = {
      command: found.executable,
      args: this.#spec.args(spec),
      env: place.environment(found.env),
      authMethodId: this.#spec.authMethodId?.() ?? null,
      mcpServers,
      ...(this.#spec.pickAuthMethod === undefined
        ? {}
        : { pickAuthMethod: this.#spec.pickAuthMethod }),
      ...(this.#spec.authenticateMeta === undefined
        ? {}
        : { authenticateMeta: this.#spec.authenticateMeta }),
    };
    const factory = this.#transport;
    return factory === undefined ? base : { ...base, transport: () => factory(base, cwd) };
  }

  #reportOf(found: Harness, outcome: AcpProbeOutcome): ProviderReport {
    const version = outcome.init.agentInfo?.version ?? found.version;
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
