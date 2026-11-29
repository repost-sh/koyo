import { errorMessage, log } from "../../log";
import type { Catalog, Command } from "../../protocol/methods";
import type { AccountLimits, Failure, ProviderId, Usage } from "../../protocol/model";
import {
  failureOf,
  type Outcome,
  processFailure,
  type ProviderSession,
  type SessionChange,
  type SessionSink,
  type SessionSpec,
  type TurnInput,
} from "../provider";
import { preparePrompt } from "../shared/prompts";
import {
  type AcpLaunch,
  applyAcpChange,
  authenticateAcp,
  closeAcpSession,
  initializeAcp,
  openOrResumeAcpSession,
  openTransport,
} from "./handshake";
import { catalogFromAcp, findModelOption, promptBlocks } from "./mapping";
import { handleAcpRequest } from "./permissions";
import { classifyAcpFailure, isBrokenCheckpointError, usageFromAcp } from "./results";
import { AcpRpc } from "./rpc";
import {
  type ConfigOption,
  type InitializeResult,
  isReplayTimelineUpdate,
  type Meta,
  type PermissionOption,
  PromptResult,
  type SessionResumeResult,
  SessionUpdateParams,
  type ToolCallPayload,
} from "./schema";
import { AcpStream } from "./stream";

export type { AcpLaunch } from "./handshake";

const FRESH_NOTICE = "The earlier conversation wasn't available, so a fresh session was started.";

/** Provider-specific configuration and vendor hooks plugged into `AcpSession`. */
export interface AcpSessionDeps {
  readonly providerId: ProviderId;
  readonly providerName: string;
  readonly suspendedUrl: string | null;
  readonly stopMs: number;
  readonly launch: (spec: SessionSpec) => Promise<AcpLaunch>;
  readonly supportsSteering?: ((init: InitializeResult) => boolean) | undefined;
  readonly sessionMeta?: ((init: InitializeResult, spec: SessionSpec) => Meta | undefined)
    | undefined;
  readonly extractLimits?: ((meta: Meta) => AccountLimits | null) | undefined;
  readonly isInteraction?: ((toolCall: ToolCallPayload) => boolean) | undefined;
  readonly optionWarning?: ((option: PermissionOption) => string | null) | undefined;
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
  readonly #stream: AcpStream;
  #spec: SessionSpec;
  #rpc: AcpRpc | undefined;
  #sessionId: string | null;
  #ready = false;
  #chain: Promise<void> = Promise.resolve();
  #configOptions: ConfigOption[] = [];
  #legacyModelId: string | null = null;
  #availableModes: string[] = [];
  #nativeAutoActive = false;
  #supportsImages = false;
  #supportsSteering = false;
  #supportsClose = false;
  #closing = false;
  #running = false;
  #promptInFlight = false;
  #pendingRequests = 0;
  #interrupted = false;
  #turnAbort = new AbortController();
  #stopping: Timer | undefined;

  readonly stopSubagent = (_key: string): void => {};

  constructor(spec: SessionSpec, sink: SessionSink, deps: AcpSessionDeps) {
    this.#spec = spec;
    this.#sessionId = spec.sessionId;
    this.#sink = sink;
    this.#deps = deps;
    this.#stream = new AcpStream(sink, {
      onOptions: (options) => {
        this.#updateOptions(options);
      },
      onCommands: (commands) => {
        deps.onCommands?.(this.#spec.cwd, commands);
      },
      onMode: (modeId) => {
        this.#nativeAutoActive = modeId === "auto";
      },
      onMeta: (meta) => {
        deps.onMeta?.(meta);
      },
      extractLimits: deps.extractLimits,
    });
  }

  start(turn: TurnInput): void {
    if (this.#running) {
      throw new Error("A turn of this session is running already.");
    }
    this.#running = true;
    this.#promptInFlight = false;
    this.#interrupted = false;
    this.#turnAbort = new AbortController();
    this.#stream.beginTurn();
    this.#then(async () => {
      await this.#runTurn(turn);
    }, (error) => {
      this.#finishTurnError(error);
    });
  }

  steer(turn: TurnInput): boolean {
    if (!this.#running || !this.#ready || !this.#supportsSteering
      || this.#pendingRequests > 0
      || this.#rpc === undefined || this.#sessionId === null) {
      return false;
    }
    const rpc = this.#rpc;
    const sessionId = this.#sessionId;
    this.#sendSteer(rpc, sessionId, turn).catch((error: unknown) => {
      log.warn(`${this.#deps.providerName} prompt steering failed`, error);
    });
    return true;
  }

  async interrupt(): Promise<void> {
    if (!this.#running) {
      return;
    }
    this.#interrupted = true;
    this.#turnAbort.abort();
    clearTimeout(this.#stopping);
    this.#stopping = setTimeout(() => {
      log.warn(`${this.#deps.providerName} didn't stop its turn in time; closing its process.`);
      this.kill();
    }, this.#deps.stopMs);
    if (this.#promptInFlight && this.#rpc !== undefined && this.#sessionId !== null) {
      this.#rpc.notify("session/cancel", { sessionId: this.#sessionId });
    }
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
    this.#spec = next;
    const changed = change.model !== undefined || change.effort !== undefined
      || change.permission !== undefined;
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
    this.#turnAbort.abort();
    const rpc = this.#rpc;
    this.#rpc = undefined;
    rpc?.kill();
    this.#finishTurn("interrupted");
    this.#sink.event({ type: "session.ended", error: null });
  }

  async close(): Promise<void> {
    if (this.#closing) {
      return;
    }
    this.#closing = true;
    this.#ready = false;
    this.#turnAbort.abort();
    clearTimeout(this.#stopping);
    const rpc = this.#rpc;
    const sessionId = this.#sessionId;
    this.#rpc = undefined;
    this.#stream.endTurn();
    if (rpc !== undefined && sessionId !== null && this.#supportsClose) {
      await closeAcpSession(rpc, sessionId, this.#deps.providerName);
    }
    await rpc?.close();
  }

  async #runTurn(turn: TurnInput): Promise<void> {
    await this.#ensureOpen();
    if (this.#stopped()) {
      this.#finishTurn("interrupted");
      return;
    }
    const rpc = this.#rpc;
    const sessionId = this.#sessionId;
    if (rpc === undefined || sessionId === null) {
      return;
    }
    const prepared = await preparePrompt(turn, this.#supportsImages);
    if (this.#stopped()) {
      this.#finishTurn("interrupted");
      return;
    }
    if (this.#rpc !== rpc) {
      return;
    }
    this.#sink.event({ type: "turn.started", promptId: turn.promptId });
    this.#promptInFlight = true;
    const result = await rpc.request(
      "session/prompt",
      { sessionId, prompt: promptBlocks(prepared) },
      PromptResult,
    );
    this.#promptInFlight = false;
    if (result._meta !== undefined) {
      this.#deps.onMeta?.(result._meta);
    }
    const lastUsage = this.#stream.lastUsage;
    const usage = result.usage === undefined && lastUsage === undefined
      ? null
      : usageFromAcp(result.usage, lastUsage);
    if (result.stopReason === "cancelled" || this.#stopped()) {
      this.#finishTurn("interrupted", null, usage);
      return;
    }
    if (result.stopReason === "refusal") {
      const refusal = failureOf("api", `${this.#deps.providerName} refused the request.`);
      this.#finishTurn("failed", refusal, usage);
      return;
    }
    this.#finishTurn("completed", null, usage);
  }

  #stopped(): boolean {
    return this.#closing || this.#interrupted;
  }

  async #sendSteer(rpc: AcpRpc, sessionId: string, turn: TurnInput): Promise<void> {
    const prepared = await preparePrompt(turn, this.#supportsImages);
    const params = { sessionId, prompt: promptBlocks(prepared) };
    await rpc.request("session/prompt", params, PromptResult);
  }

  #finishTurn(outcome: Outcome, failure: Failure | null = null, usage: Usage | null = null): void {
    clearTimeout(this.#stopping);
    this.#stream.endTurn();
    if (!this.#running) {
      return;
    }
    this.#running = false;
    this.#promptInFlight = false;
    this.#sink.event({ type: "turn.finished", outcome, failure, usage });
  }

  #finishTurnError(error: unknown): void {
    if (!this.#running) {
      return;
    }
    if (this.#interrupted || this.#closing) {
      this.#finishTurn("interrupted");
      return;
    }
    const raw = errorMessage(error);
    const failure = this.#rpc === undefined
      ? processFailure(raw)
      : classifyAcpFailure(error, {
          providerName: this.#deps.providerName,
          suspendedUrl: this.#deps.suspendedUrl,
        });
    const brokenCheckpoint = this.#rpc !== undefined && isBrokenCheckpointError(raw);
    this.#finishTurn("failed", failure);
    if (brokenCheckpoint) {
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

  async #ensureOpen(): Promise<void> {
    if (this.#ready && this.#rpc !== undefined && this.#sessionId !== null) {
      return;
    }
    const launch = await this.#deps.launch(this.#spec);
    if (this.#closing || this.#interrupted) {
      return;
    }
    const transport = openTransport(launch, this.#spec.cwd, this.#deps.providerName);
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
    try {
      const init = await initializeAcp(rpc);
      this.#recordCapabilities(init);
      await authenticateAcp(rpc, launch.authMethodId, init);
      await this.#openSession(rpc, init, launch);
      await this.#applyChange({
        ...(this.#spec.model === null ? {} : { model: this.#spec.model }),
        ...(this.#spec.effort === null ? {} : { effort: this.#spec.effort }),
        permission: this.#spec.permission,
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
      ?? this.#legacyModelId;
    this.#sink.event({
      type: "session.ready",
      mode: this.#spec.permission ?? "ask",
      model,
      ...(this.#sessionId === null ? {} : { sessionId: this.#sessionId }),
    });
  }

  #recordCapabilities(init: InitializeResult): void {
    const caps = init.agentCapabilities;
    this.#supportsImages = caps?.promptCapabilities?.image === true;
    this.#supportsClose = caps?.sessionCapabilities?.close !== undefined;
    this.#supportsSteering = this.#deps.supportsSteering?.(init) === true;
    if (init._meta !== undefined) {
      this.#deps.onMeta?.(init._meta);
    }
    if (caps?._meta !== undefined) {
      this.#deps.onMeta?.(caps._meta);
    }
  }

  async #openSession(rpc: AcpRpc, init: InitializeResult, launch: AcpLaunch): Promise<void> {
    const opened = await openOrResumeAcpSession(rpc, init, {
      sessionId: this.#sessionId,
      resume: this.#spec.resume,
      cwd: this.#spec.cwd,
      mcpServers: launch.mcpServers ?? [],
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
  }

  #ingestSessionState(state: SessionResumeResult): void {
    this.#legacyModelId = state.models?.currentModelId ?? this.#legacyModelId;
    this.#updateOptions(state.configOptions, state.models);
    if (state.modes?.availableModes !== undefined) {
      this.#availableModes = state.modes.availableModes.map((mode) => mode.id);
    }
    if (state.modes?.currentModeId !== undefined) {
      this.#nativeAutoActive = state.modes.currentModeId === "auto";
    }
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
      nativeAutoActive: this.#nativeAutoActive,
    }, change);
    this.#nativeAutoActive = applied.nativeAutoActive;
    if (applied.optionsChanged) {
      this.#updateOptions(applied.configOptions);
    }
  }

  #updateOptions(
    options: readonly ConfigOption[] | undefined,
    legacyModels?: SessionResumeResult["models"],
  ): void {
    if (options !== undefined) {
      this.#configOptions = [...options];
    }
    if (options !== undefined || legacyModels !== undefined) {
      this.#deps.onCatalog?.(
        this.#spec.cwd,
        catalogFromAcp({ configOptions: options, legacyModels }),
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
    try {
      return await handleAcpRequest(method, params, {
        mode: this.#spec.permission,
        nativeAutoActive: this.#nativeAutoActive,
        sink: this.#sink,
        signal: AbortSignal.any([signal, this.#turnAbort.signal]),
        isInteraction: this.#deps.isInteraction,
        optionWarning: this.#deps.optionWarning,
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
    this.#turnAbort.abort();
    if (this.#closing) {
      return;
    }
    const outcome: Outcome = this.#interrupted ? "interrupted" : "failed";
    const message = reason === "" ? `${this.#deps.providerName} exited unexpectedly.` : reason;
    this.#finishTurn(outcome, this.#interrupted ? null : processFailure(message));
    this.#sink.event({ type: "session.ended", error: reason === "" ? null : reason });
  }

  #then(work: () => Promise<void>, failed: (error: unknown) => void): void {
    this.#chain = this.#chain.then(work).catch(failed);
  }
}
