import type { Place } from "../../place/place";
import type { AccountLimits } from "../../protocol/limits";
import type { Catalog, Command } from "../../protocol/methods";
import type { Item, Mode, ProviderId, Usage } from "../../protocol/model";
import type { CliChat, CliReport, Koyo } from "../cli";
import type { Config, SessionSink, SessionSpec } from "../provider";
import type { ToolBody } from "../shared/bounds";
import type { Env } from "../shared/environment";
import type { ElicitationParser } from "./elicitation";
import type { AcpLaunch } from "./handshake";
import type { AcpCatalogInput, MappedTool } from "./mapping";
import type { AcpRpc } from "./rpc";
import type {
  ContentBlock,
  InitializeResult,
  Meta,
  PermissionOption,
  SessionUpdate,
  ToolCallPayload,
} from "./schema";
import type { PromptWire } from "./turn";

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
  readonly refusal: (config: Config) => string | null;
  readonly resume: (conversation: string) => string[];
  readonly ask: (text: string) => string[];
  readonly adds: (files: string) => string[];
  readonly own: (config: Config) => string[];
  readonly prepare: (chat: CliChat, bin: CliBin) => Promise<void>;
  readonly report: (
    event: string,
    payload: unknown,
    config: Config,
    mode: Mode | null,
  ) => CliReport;
  readonly isSetUp: (bin: CliBin) => Promise<boolean>;
  readonly setUp: (on: boolean, koyo: Koyo, files: string, bin: CliBin) => Promise<void>;
  readonly instructions: (config: Config) => string | null;
}

/** Result of synchronizing Koyo's permission & plan mode onto an ACP session. */
export interface SyncedMode {
  readonly currentModeId: string | null;
  readonly nativeAuto: boolean;
}

/** Wire handle passed to an observer once an ACP session is opened. */
export interface ObserverWire {
  readonly rpc: AcpRpc;
  readonly cwd: string;
}

/** Context passed to a provider-specific inbound ACP request handler. */
export interface CustomRequestContext {
  readonly cwd: string;
  readonly sink: SessionSink;
  readonly signal: AbortSignal;
  readonly parseElicitation?: ElicitationParser | undefined;
}

/** Provider-specific observer hooking into live ACP session tool calls and lifecycle. */
export interface AcpSessionObserver {
  readonly onSession: (sessionId: string, env: Env, wire?: ObserverWire) => void;
  readonly onModel?: (model: string | null, contextWindow?: number | null) => void;
  readonly onTool: (call: ToolCallPayload, status: Item["status"]) => boolean;
  readonly onChildUpdate?: (sessionId: string, update: SessionUpdate) => void;
  readonly onNotification?: (method: string, params: unknown) => void;
  readonly takeTurnUsage?: () => Usage | null;
  readonly stopSubagent: (key: string) => void;
  readonly dispose: () => void;
}

/** Optional vendor-specific hooks plugged into `AcpSession`. */
export interface AcpSessionHooks {
  readonly supportsSteering?: ((init: InitializeResult) => boolean) | undefined;
  readonly sendSteer?: ((wire: PromptWire, blocks: readonly ContentBlock[]) => Promise<void>)
    | undefined;
  readonly sessionMeta?: ((init: InitializeResult, spec: SessionSpec) => Meta | undefined)
    | undefined;
  readonly syncMode?: ((
    rpc: AcpRpc,
    sessionId: string,
    desired: { readonly permission: Mode | null; readonly plan: boolean },
  ) => Promise<SyncedMode>) | undefined;
  readonly setModel?: ((
    rpc: AcpRpc,
    sessionId: string,
    model: { readonly modelId: string; readonly contextWindow: number | null },
  ) => Promise<void>) | undefined;
  readonly fetchCommands?: ((rpc: AcpRpc, sessionId: string) => Promise<Command[]>) | undefined;
  readonly extractLimits?: ((meta: Meta) => AccountLimits | null) | undefined;
  readonly isInteraction?: ((toolCall: ToolCallPayload) => boolean) | undefined;
  readonly koyoTool?: ((toolCall: ToolCallPayload, name: string) => string | undefined) | undefined;
  readonly parseElicitation?: ElicitationParser | undefined;
  readonly onCustomRequest?: ((
    method: string,
    params: unknown,
    context: CustomRequestContext,
  ) => Promise<unknown>) | undefined;
  readonly optionWarning?: ((option: PermissionOption) => string | null) | undefined;
  readonly mapTool?:
    | ((call: ToolCallPayload, mapped: MappedTool, previous?: ToolBody) => MappedTool)
    | undefined;
  readonly mapCatalog?: ((catalog: Catalog, input: AcpCatalogInput) => Catalog) | undefined;
  readonly createObserver?: ((sink: SessionSink) => AcpSessionObserver) | undefined;
}

/** Provider-specific configuration and vendor hooks plugged into `AcpSession`. */
export interface AcpSessionDeps extends AcpSessionHooks {
  readonly providerId: ProviderId;
  readonly providerName: string;
  readonly suspendedUrl: string | null;
  readonly stopMs: number;
  /**
   * Where the session's folder is, which its CLI runs in and the files its messages name by path
   * are put in.
   */
  readonly place: Place;
  readonly launch: (spec: SessionSpec) => Promise<AcpLaunch>;
  readonly needsReopen?: ((before: SessionSpec, after: SessionSpec) => boolean) | undefined;
  readonly onCatalog?: (cwd: string, catalog: Catalog) => void;
  readonly onCommands?: (cwd: string, commands: Command[]) => void;
  readonly onMeta?: (meta: Meta) => void;
}
