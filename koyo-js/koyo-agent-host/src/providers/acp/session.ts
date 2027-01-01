import { errorMessage, log } from "../../log";
import type { Place } from "../../place/place";
import type { AccountLimits } from "../../protocol/limits";
import type { Catalog, Command } from "../../protocol/methods";
import type { Item, ProviderId } from "../../protocol/model";
import {
  processFailure,
  type ProviderSession,
  type SessionChange,
  type SessionSink,
  type SessionSpec,
  type TurnInput,
} from "../provider";
import type { ToolBody } from "../shared/bounds";
import type { Env } from "../shared/environment";
import { carryAttachments, preparePrompt } from "../shared/prompts";
import type { ElicitationParser } from "./elicitation";
import {
  type AcpLaunch,
  applyAcpChange,
  authenticateAcp,
  authMethodOf,
  closeAcpSession,
  initializeAcp,
  openOrResumeAcpSession,
  openTransport,
} from "./handshake";
import {
  type AcpCatalogInput,
  catalogFromAcp,
  findModelOption,
  type MappedTool,
  promptBlocks,
} from "./mapping";
import { handleAcpRequest } from "./permissions";
import { usageFromAcp } from "./results";
import { AcpRpc } from "./rpc";
import {
  type ConfigOption,
  type ContentBlock,
  type InitializeResult,
  isReplayTimelineUpdate,
  type Meta,
  type PermissionOption,
  type SessionResumeResult,
  SessionUpdateParams,
  type ToolCallPayload,
} from "./schema";
import { AcpStream } from "./stream";
import { AcpTurn, type PromptWire, type TurnEnding } from "./turn";

export type { AcpLaunch } from "./handshake";

const FRESH_NOTICE = "The earlier conversation wasn't available, so a fresh session was started.";

/** Provider-specific observer hooking into live ACP session tool calls and lifecycle. */
export interface AcpSessionObserver {
  readonly onSession: (sessionId: string, env: Env) => void;
  readonly onModel?: (model: string | null) => void;
  readonly onTool: (call: ToolCallPayload, status: Item["status"]) => boolean;
  readonly stopSubagent: (key: string) => void;
  readonly dispose: () => void;
}

/** Optional vendor-specific hooks plugged into `AcpSession`. */
export interface AcpSessionHooks {
  readonly supportsSteering?: ((init: InitializeResult) => boolean) | undefined;
  readonly sessionMeta?: ((init: InitializeResult, spec: SessionSpec) => Meta | undefined)
    | undefined;
  readonly extractLimits?: ((meta: Meta) => AccountLimits | null) | undefined;
  readonly isInteraction?: ((toolCall: ToolCallPayload) => boolean) | undefined;
  readonly koyoTool?: ((toolCall: ToolCallPayload, name: string) => string | undefined) | undefined;
  readonly parseElicitation?: ElicitationParser | undefined;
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

/**
 * Live conversation over ACP v1 JSON-RPC 2.0 stdio transport (`agy acp`, `gemini --acp`).
 * Keeps permission mode changes live on the client side without restarting the child process.
 */
export class AcpSession implements ProviderSession {
  readonly #sink: SessionSink;
  readonly #deps: AcpSessionDeps;
  readonly #observer: AcpSessionObserver | undefined;
  readonly #stream: AcpStream;
  #spec: SessionSpec;
  #rpc: AcpRpc | undefined;
  #sessionId: string | null;
  #ready = false;
  #chain: Promise<void> = Promise.resolve();
  #configOptions: ConfigOption[] = [];
  #legacyModels: SessionResumeResult["models"] | undefined;
  #availableModes: string[] = [];
  #currentModeId: string | null = null;
  #supportsImages = false;
  #supportsAudio = false;
  #supportsEmbeddedContext = false;
  #supportsSteering = false;
  #supportsClose = false;
  #closing = false;
  #turn: AcpTurn | undefined;
  #pendingRequests = 0;

  stopSubagent(key: string): void {
    this.#observer?.stopSubagent(key);
  }

  constructor(spec: SessionSpec, sink: SessionSink, deps: AcpSessionDeps) {
    this.#spec = spec;
    this.#sessionId = spec.sessionId;
    this.#sink = sink;
    this.#deps = deps;
    this.#observer = deps.createObserver?.(sink);
    this.#stream = new AcpStream(sink, {
      onOptions: (options) => {
        this.#updateOptions(options);
      },
      onCommands: (commands) => {
        deps.onCommands?.(this.#spec.cwd, commands);
      },
      onMode: (modeId) => {
        this.#currentModeId = modeId;
      },
      onMeta: (meta) => {
        deps.onMeta?.(meta);
      },
      onTool: (call, status) => this.#observer?.onTool(call, status) === true,
      mapTool: deps.mapTool,
      extractLimits: deps.extractLimits,
    });
  }

  start(input: TurnInput): void {
    if (this.#turn !== undefined) {
      throw new Error("A turn of this session is running already.");
    }
    const turn = new AcpTurn({
      providerName: this.#deps.providerName,
      suspendedUrl: this.#deps.suspendedUrl,
      stopMs: this.#deps.stopMs,
      started: () => {
        this.#sink.event({ type: "turn.started", promptId: input.promptId });
      },
      overdue: () => {
        log.warn(`${this.#deps.providerName} didn't stop its turn in time; closing its process.`);
        this.kill();
      },
      ended: (ending) => {
        this.#turnEnded(ending);
      },
    });
    this.#turn = turn;
    this.#stream.beginTurn();
    this.#then(async () => {
      turn.begin(await this.#open(turn.signal), async () => await this.#blocks(input));
      await turn.ended;
    }, (error) => {
      turn.abandon(processFailure(errorMessage(error)));
    });
  }

  steer(input: TurnInput): boolean {
    return this.#supportsSteering && this.#pendingRequests === 0
      && (this.#turn?.steer(async () => await this.#blocks(input)) ?? false);
  }

  async interrupt(): Promise<void> {
    this.#turn?.stop();
    await Promise.resolve();
  }

  configure(change: SessionChange): "applied" | "reopen" {
    const next: SessionSpec = { ...this.#spec, ...change };
    if (!this.#ready || this.#rpc === undefined || this.#sessionId === null) {
      this.#spec = next;
      return "applied";
    }
    if ((change.model !== undefined && next.model === null)
      || (change.effort !== undefined && next.effort === null)) {
      return "reopen";
    }
    const reopen = this.#deps.needsReopen?.(this.#spec, next) === true;
    this.#spec = next;
    if (reopen) {
      return "reopen";
    }
    const changed = change.model !== undefined || change.effort !== undefined
      || change.fast !== undefined || change.permission !== undefined || change.plan !== undefined;
    if (changed) {
      this.#then(async () => {
        await this.#applyChange(change);
      }, (error) => {
        log.warn(`${this.#deps.providerName} settings update failed`, error);
      });
    }
    return "applied";
  }

  kill(): void {
    if (this.#closing) {
      return;
    }
    this.#closing = true;
    this.#ready = false;
    this.#observer?.dispose();
    const rpc = this.#rpc;
    this.#rpc = undefined;
    rpc?.kill();
    this.#turn?.abandon(null);
    this.#sink.event({ type: "session.ended", error: null });
  }

  async close(): Promise<void> {
    if (this.#closing) {
      return;
    }
    this.#closing = true;
    this.#ready = false;
    this.#observer?.dispose();
    const rpc = this.#rpc;
    const sessionId = this.#sessionId;
    this.#rpc = undefined;
    this.#turn?.abandon(null);
    if (rpc !== undefined && sessionId !== null && this.#supportsClose) {
      await closeAcpSession(rpc, sessionId, this.#deps.providerName);
    }
    await rpc?.close();
  }

  async #blocks(input: TurnInput): Promise<ContentBlock[]> {
    const caps = {
      images: this.#supportsImages,
      audio: this.#supportsAudio,
      embeddedContext: this.#supportsEmbeddedContext,
    };
    await carryAttachments(this.#deps.place, input, caps);
    return promptBlocks(await preparePrompt(input, caps));
  }

  #turnEnded(ending: TurnEnding): void {
    const { outcome, failure, result } = ending;
    if (result?._meta !== undefined) {
      this.#deps.onMeta?.(result._meta);
    }
    const lastUsage = this.#stream.lastUsage;
    const usage = result === null || (result.usage === undefined && lastUsage === undefined)
      ? null
      : usageFromAcp(result.usage, lastUsage);
    this.#stream.endTurn();
    this.#turn = undefined;
    this.#sink.event({ type: "turn.finished", outcome, failure, usage });
    if (ending.resetSession) {
      this.#resetBrokenSession();
    }
  }

  #resetBrokenSession(): void {
    const rpc = this.#rpc;
    this.#rpc = undefined;
    this.#ready = false;
    this.#sessionId = null;
    this.#closing = true;
    rpc?.kill();
    this.#sink.event({ type: "session.ended", error: null, resetSession: true });
  }

  /** Opens the session if it isn't open; throws once `stopped` says its turn is. */
  async #open(stopped: AbortSignal): Promise<PromptWire> {
    if (this.#ready && this.#rpc !== undefined && this.#sessionId !== null) {
      return { rpc: this.#rpc, sessionId: this.#sessionId };
    }
    const launch = await this.#deps.launch(this.#spec);
    stopped.throwIfAborted();
    const transport = openTransport(
      launch,
      this.#deps.place,
      this.#spec.cwd,
      this.#deps.providerName,
    );
    const rpc = new AcpRpc(transport, {
      onNotification: (method, params) => {
        this.#onNotification(method, params);
      },
      onRequest: async (method, params, signal) => await this.#onRequest(method, params, signal),
      onExit: (status, stderr) => {
        this.#onRpcExit(rpc, status.error?.message ?? stderr);
      },
    });
    this.#rpc = rpc;
    let sessionId: string;
    try {
      const init = await initializeAcp(rpc);
      this.#recordCapabilities(init);
      await authenticateAcp(
        rpc,
        authMethodOf(launch, init),
        init,
        launch.authenticateMeta === undefined ? {} : { meta: launch.authenticateMeta },
      );
      sessionId = await this.#openSession(rpc, init, launch);
      await this.#applyChange({
        ...(this.#spec.model === null ? {} : { model: this.#spec.model }),
        ...(this.#spec.effort === null ? {} : { effort: this.#spec.effort }),
        fast: this.#spec.fast,
        permission: this.#spec.permission,
        plan: this.#spec.plan,
      });
      this.#ready = true;
    } catch (error) {
      this.#ready = false;
      if (this.#rpc === rpc) {
        this.#rpc = undefined;
      }
      rpc.kill();
      throw error;
    }
    const model = this.#spec.model
      ?? findModelOption(this.#configOptions)?.currentValue
      ?? this.#legacyModels?.currentModelId
      ?? null;
    this.#observer?.onModel?.(model);
    this.#sink.event({
      type: "session.ready",
      mode: this.#spec.permission ?? "ask",
      model,
      sessionId,
    });
    return { rpc, sessionId };
  }

  #recordCapabilities(init: InitializeResult): void {
    const caps = init.agentCapabilities;
    this.#supportsImages = caps?.promptCapabilities?.image === true;
    this.#supportsAudio = caps?.promptCapabilities?.audio === true;
    this.#supportsEmbeddedContext = caps?.promptCapabilities?.embeddedContext === true;
    this.#supportsClose = caps?.sessionCapabilities?.close !== undefined;
    this.#supportsSteering = this.#deps.supportsSteering?.(init) === true;
    if (init._meta !== undefined) {
      this.#deps.onMeta?.(init._meta);
    }
    if (caps?._meta !== undefined) {
      this.#deps.onMeta?.(caps._meta);
    }
  }

  async #openSession(rpc: AcpRpc, init: InitializeResult, launch: AcpLaunch): Promise<string> {
    const opened = await openOrResumeAcpSession(rpc, init, {
      sessionId: this.#sessionId,
      resume: this.#spec.resume,
      cwd: this.#spec.cwd,
      mcpServers: launch.mcpServers ?? [],
      additionalDirectories: this.#spec.additionalDirectories,
      providerName: this.#deps.providerName,
      meta: this.#deps.sessionMeta?.(init, this.#spec),
      setReplaying: (value) => {
        this.#stream.replaying = value;
      },
      onFreshFallback: () => {
        this.#sink.event({ type: "notice", level: "warning", text: FRESH_NOTICE });
      },
    });
    this.#sessionId = opened.sessionId;
    this.#ingestSessionState(opened.state);
    this.#observer?.onSession(opened.sessionId, launch.env);
    return opened.sessionId;
  }

  #ingestSessionState(state: SessionResumeResult): void {
    if (state.models !== undefined) {
      this.#legacyModels = state.models;
    }
    if (state.modes?.availableModes !== undefined) {
      this.#availableModes = state.modes.availableModes.map((mode) => mode.id);
    }
    if (state.modes?.currentModeId !== undefined) {
      this.#currentModeId = state.modes.currentModeId;
    }
    this.#updateOptions(state.configOptions, state.models !== undefined);
    if (state._meta !== undefined) {
      this.#deps.onMeta?.(state._meta);
    }
  }

  async #applyChange(change: SessionChange): Promise<void> {
    if (this.#rpc === undefined || this.#sessionId === null) {
      return;
    }
    const applied = await applyAcpChange(this.#rpc, {
      sessionId: this.#sessionId,
      configOptions: this.#configOptions,
      availableModes: this.#availableModes,
      currentModeId: this.#currentModeId,
      permission: this.#spec.permission,
      plan: this.#spec.plan,
    }, change);
    this.#currentModeId = applied.currentModeId;
    if (applied.optionsChanged) {
      this.#updateOptions(applied.configOptions);
    }
    if (change.model !== undefined) {
      this.#observer?.onModel?.(change.model);
    }
  }

  #updateOptions(options: readonly ConfigOption[] | undefined, modelsChanged = false): void {
    if (options !== undefined) {
      this.#configOptions = [...options];
    }
    if (options !== undefined || modelsChanged) {
      this.#deps.onCatalog?.(
        this.#spec.cwd,
        catalogFromAcp({
          configOptions: options,
          legacyModels: this.#legacyModels,
          availableModes: this.#availableModes,
        }, this.#deps.mapCatalog),
      );
    }
  }

  #onNotification(method: string, params: unknown): void {
    if (method !== "session/update") {
      return;
    }
    if (this.#stream.replaying && isReplayTimelineUpdate(params)) {
      return;
    }
    const parsed = SessionUpdateParams.safeParse(params);
    if (!parsed.success) {
      log.debug(`Ignoring unrecognized session/update: ${parsed.error.message}`);
      return;
    }
    this.#stream.handle(parsed.data.update);
  }

  async #onRequest(method: string, params: unknown, signal: AbortSignal): Promise<unknown> {
    this.#pendingRequests += 1;
    const turn = this.#turn;
    try {
      return await handleAcpRequest(method, params, {
        mode: this.#spec.permission,
        nativeAutoActive: this.#currentModeId === "auto",
        sink: this.#sink,
        signal: turn === undefined ? signal : AbortSignal.any([signal, turn.signal]),
        isInteraction: this.#deps.isInteraction,
        koyoTool: this.#deps.koyoTool,
        parseElicitation: this.#deps.parseElicitation,
        optionWarning: this.#deps.optionWarning,
        mapTool: this.#deps.mapTool,
        onDeclined: (toolCallId) => {
          this.#stream.markDeclined(toolCallId);
        },
        onCancel: () => {
          this.interrupt().catch((error: unknown) => {
            log.warn("Cancelling turn after declined permission failed", error);
          });
        },
      });
    } finally {
      this.#pendingRequests = Math.max(0, this.#pendingRequests - 1);
    }
  }

  #onRpcExit(rpc: AcpRpc, reason: string): void {
    if (this.#rpc !== rpc) {
      return;
    }
    this.#rpc = undefined;
    this.#ready = false;
    if (this.#closing) {
      return;
    }
    const message = reason === "" ? `${this.#deps.providerName} exited unexpectedly.` : reason;
    this.#turn?.abandon(processFailure(message));
    this.#sink.event({ type: "session.ended", error: reason === "" ? null : reason });
  }

  #then(work: () => Promise<void>, failed: (error: unknown) => void): void {
    this.#chain = this.#chain.then(work).catch(failed);
  }
}
