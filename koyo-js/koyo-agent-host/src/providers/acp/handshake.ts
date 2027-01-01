import { z } from "zod";

import { log } from "../../log";
import type { Place } from "../../place/place";
import { HOST_VERSION } from "../../protocol/build";
import type { Mode } from "../../protocol/model";
import type { SessionChange } from "../provider";
import type { Env } from "../shared/environment";
import type { AcpSessionHooks } from "./hooks";
import {
  acpValueForEffort,
  findEffortOption,
  findFastOption,
  findModelOption,
  withOptionValue,
} from "./mapping";
import { AcpRpc, type AcpTransport, RpcError, spawnTransport } from "./rpc";
import {
  type AcpMcpServer,
  AuthenticateResult,
  type ConfigOption,
  InitializeResult,
  type Meta,
  SessionNewResult,
  SessionResumeResult,
  SetConfigOptionResult,
} from "./schema";

/** Launch parameters returned asynchronously when an ACP session is ready to spawn. */
export interface AcpLaunch {
  readonly command: string;
  readonly args: readonly string[];
  readonly env: Env;
  readonly authMethodId?: string | null | undefined;
  readonly pickAuthMethod?: ((init: InitializeResult) => string | null) | undefined;
  readonly authenticateMeta?: Meta | undefined;
  readonly mcpServers?: readonly AcpMcpServer[] | undefined;
  /** Optional custom transport factory used by unit tests. */
  readonly transport?: (() => AcpTransport) | undefined;
}

/**
 * Opens `launch`'s injected test transport or spawns the ACP subprocess transport, in `cwd` of
 * `place`, the folder's place.
 */
export function openTransport(
  launch: AcpLaunch,
  place: Place,
  cwd: string,
  label: string,
): AcpTransport {
  const { command, args, env } = launch;
  return launch.transport === undefined
    ? spawnTransport(place.process({ command, args, cwd, env }), label)
    : launch.transport();
}

/** Timeout for `initialize` and `session/new` / `session/resume` handshakes. */
export const HANDSHAKE_MS = 30_000;
/** Timeout for quick best-effort `session/close` before terminating the process. */
export const CLOSE_MS = 2_000;
const EmptyResult = z.unknown();

/** Performs the ACP v1 `initialize` handshake keeping native fs/terminal tools on the agent. */
export async function initializeAcp(
  rpc: AcpRpc,
  timeoutMs: number = HANDSHAKE_MS,
): Promise<InitializeResult> {
  return await rpc.request("initialize", {
    protocolVersion: 1,
    clientCapabilities: {
      fs: { readTextFile: false, writeTextFile: false },
      terminal: false,
      elicitation: { form: {} },
    },
    clientInfo: { name: "koyo", title: "Koyo", version: String(HOST_VERSION) },
  }, InitializeResult, timeoutMs);
}

/** Authenticates the ACP peer using `launch`'s method and optional `_meta` when offered. */
export async function authenticateAcp(
  rpc: AcpRpc,
  launch: AcpLaunch,
  init: InitializeResult,
  timeoutMs: number = HANDSHAKE_MS,
): Promise<Meta | undefined> {
  const authMethodId = launch.pickAuthMethod?.(init) ?? launch.authMethodId ?? null;
  if (authMethodId === null) {
    return undefined;
  }
  const offered = init.authMethods ?? [];
  if (offered.length > 0 && !offered.some((method) => method.id === authMethodId)) {
    return undefined;
  }
  const result = await rpc.request("authenticate", {
    methodId: authMethodId,
    ...(launch.authenticateMeta === undefined ? {} : { _meta: launch.authenticateMeta }),
  }, AuthenticateResult, timeoutMs);
  return result?._meta;
}

/** Calls ACP `session/new` with optional `additionalDirectories` and vendor `_meta`. */
export async function createAcpSession(
  rpc: AcpRpc,
  options: {
    readonly cwd: string;
    readonly mcpServers: readonly AcpMcpServer[];
    readonly additionalDirectories?: readonly string[] | undefined;
    readonly meta?: Meta | undefined;
    readonly timeoutMs?: number | undefined;
  },
): Promise<SessionNewResult> {
  const dirs = options.additionalDirectories ?? [];
  return await rpc.request("session/new", {
    cwd: options.cwd,
    mcpServers: options.mcpServers,
    ...(dirs.length === 0 ? {} : { additionalDirectories: dirs }),
    ...(options.meta === undefined ? {} : { _meta: options.meta }),
  }, SessionNewResult, options.timeoutMs ?? HANDSHAKE_MS);
}

/** Calls ACP `session/fork` to branch an existing conversation into a new session id. */
export async function forkAcpSession(
  rpc: AcpRpc,
  options: {
    readonly sessionId: string;
    readonly cwd: string;
    readonly mcpServers?: readonly AcpMcpServer[] | undefined;
    readonly timeoutMs?: number | undefined;
  },
): Promise<SessionNewResult> {
  return await rpc.request("session/fork", {
    sessionId: options.sessionId,
    cwd: options.cwd,
    mcpServers: options.mcpServers ?? [],
  }, SessionNewResult, options.timeoutMs ?? HANDSHAKE_MS);
}

/**
 * Attempts `session/resume` (or `session/load` with replay suppression), returning `null` when
 * the server reports the session unavailable. Rethrows transport/connection errors.
 */
export async function resumeAcpSession(
  rpc: AcpRpc,
  init: InitializeResult,
  options: {
    readonly sessionId: string;
    readonly cwd: string;
    readonly mcpServers: readonly AcpMcpServer[];
    readonly providerName: string;
    readonly setReplaying: (replaying: boolean) => void;
    readonly timeoutMs?: number | undefined;
  },
): Promise<SessionResumeResult | null> {
  const caps = init.agentCapabilities;
  const canResume = caps?.sessionCapabilities?.resume !== undefined;
  const canLoad = caps?.loadSession === true;
  if (!canResume && !canLoad) {
    return null;
  }
  const method = canResume ? "session/resume" : "session/load";
  options.setReplaying(!canResume);
  try {
    return await rpc.request(
      method,
      { sessionId: options.sessionId, cwd: options.cwd, mcpServers: options.mcpServers },
      SessionResumeResult,
      options.timeoutMs ?? HANDSHAKE_MS,
    );
  } catch (error) {
    if (!(error instanceof RpcError) || rpc.closed) {
      throw error;
    }
    log.warn(`${options.providerName} ${method} failed; starting fresh`, error);
    return null;
  } finally {
    options.setReplaying(false);
  }
}

/** Applies a single ACP `session/set_config_option` if the target differs from `currentValue`. */
export async function setAcpConfigOption(
  rpc: AcpRpc,
  sessionId: string,
  options: readonly ConfigOption[],
  target: { readonly option: ConfigOption; readonly value: string },
): Promise<ConfigOption[]> {
  if (target.option.currentValue === target.value) {
    return [...options];
  }
  const res = await rpc.request("session/set_config_option", {
    sessionId,
    configId: target.option.id,
    value: target.value,
  }, SetConfigOptionResult, HANDSHAKE_MS);
  return res.configOptions ?? withOptionValue(options, target.option.id, target.value);
}

/** Applies model, effort, plan and native mode changes onto an open ACP session. */
export async function applyAcpChange(
  rpc: AcpRpc,
  state: {
    readonly sessionId: string;
    readonly configOptions: readonly ConfigOption[];
    readonly availableModes: readonly string[];
    readonly currentModeId: string | null;
    readonly nativeAuto: boolean;
    readonly model: string | null;
    readonly contextWindow: number | null;
    readonly permission: Mode | null;
    readonly plan: boolean;
    readonly setModel?: AcpSessionHooks["setModel"];
    readonly syncMode?: AcpSessionHooks["syncMode"];
  },
  change: SessionChange,
): Promise<{
  readonly configOptions: ConfigOption[];
  readonly optionsChanged: boolean;
  readonly currentModeId: string | null;
  readonly nativeAuto: boolean;
}> {
  let options = [...state.configOptions];
  let optionsChanged = false;
  const applyOption = async (
    option: ConfigOption | undefined,
    value: string | undefined,
  ): Promise<void> => {
    if (option === undefined || value === undefined || option.currentValue === value) {
      return;
    }
    options = await setAcpConfigOption(rpc, state.sessionId, options, { option, value });
    optionsChanged = true;
  };
  const modelChanged = change.model !== undefined || change.contextWindow !== undefined;
  if (modelChanged) {
    const modelOpt = findModelOption(options);
    const modelId = change.model ?? state.model ?? modelOpt?.currentValue ?? null;
    const contextWindow = change.contextWindow === undefined
      ? state.contextWindow
      : change.contextWindow;
    if (state.setModel !== undefined && modelId !== null) {
      await state.setModel(rpc, state.sessionId, { modelId, contextWindow });
      if (modelOpt !== undefined && modelOpt.currentValue !== modelId) {
        options = withOptionValue(options, modelOpt.id, modelId);
        optionsChanged = true;
      }
    } else if (change.model !== undefined && change.model !== null) {
      await applyOption(modelOpt, change.model);
    }
  }
  if (change.effort !== undefined && change.effort !== null) {
    const effortOpt = findEffortOption(options);
    await applyOption(
      effortOpt,
      effortOpt === undefined ? undefined : acpValueForEffort(change.effort, effortOpt),
    );
  }
  if (change.fast !== undefined) {
    await applyOption(findFastOption(options), change.fast ? "true" : "false");
  }
  let currentModeId = state.currentModeId;
  let nativeAuto = state.nativeAuto;
  if (change.permission !== undefined || change.plan !== undefined) {
    const desired = {
      permission: change.permission ?? state.permission,
      plan: change.plan ?? state.plan,
    };
    if (state.syncMode === undefined) {
      currentModeId = await syncNativeMode(
        rpc,
        state.sessionId,
        { availableModes: state.availableModes, currentModeId },
        desired,
      );
      nativeAuto = currentModeId === "auto";
    } else {
      ({ currentModeId, nativeAuto } = await state.syncMode(rpc, state.sessionId, desired));
    }
  }
  return { configOptions: options, optionsChanged, currentModeId, nativeAuto };
}

const NATIVE_MODES: Readonly<Record<Mode, readonly string[]>> = {
  full_access: ["yolo", "bypassPermissions"],
  auto: ["auto"],
  accept_edits: ["accept-edits", "auto_edit", "acceptEdits"],
  ask: [],
};

function targetNativeMode(
  availableModes: readonly string[],
  desired: { readonly permission: Mode | null; readonly plan: boolean },
): string | null {
  const candidates = [
    ...(desired.plan ? ["plan"] : []),
    ...(desired.permission === null ? [] : NATIVE_MODES[desired.permission]),
    "default",
  ];
  return candidates.find((id) => availableModes.includes(id)) ?? null;
}

async function syncNativeMode(
  rpc: AcpRpc,
  sessionId: string,
  state: {
    readonly availableModes: readonly string[];
    readonly currentModeId: string | null;
  },
  desired: { readonly permission: Mode | null; readonly plan: boolean },
): Promise<string | null> {
  const modeId = targetNativeMode(state.availableModes, desired);
  if (modeId === null || modeId === state.currentModeId) {
    return state.currentModeId;
  }
  await rpc.request("session/set_mode", { sessionId, modeId }, EmptyResult, HANDSHAKE_MS);
  return modeId;
}

/** Resumes `options.sessionId` when requested, falling back to `session/new` on failure. */
export async function openOrResumeAcpSession(
  rpc: AcpRpc,
  init: InitializeResult,
  options: {
    readonly sessionId: string | null;
    readonly resume: boolean;
    readonly cwd: string;
    readonly mcpServers: readonly AcpMcpServer[];
    readonly additionalDirectories?: readonly string[] | undefined;
    readonly providerName: string;
    readonly meta?: Meta | undefined;
    readonly setReplaying: (value: boolean) => void;
    readonly onFreshFallback: () => void;
  },
): Promise<{ readonly sessionId: string; readonly state: SessionResumeResult }> {
  if (options.resume && options.sessionId !== null) {
    const resumed = await resumeAcpSession(rpc, init, {
      sessionId: options.sessionId,
      cwd: options.cwd,
      mcpServers: options.mcpServers,
      providerName: options.providerName,
      setReplaying: options.setReplaying,
    });
    if (resumed !== null) {
      return { sessionId: options.sessionId, state: resumed };
    }
    options.onFreshFallback();
  }
  const supportsExtra = init.agentCapabilities?.sessionCapabilities?.additionalDirectories
    !== undefined;
  const created = await createAcpSession(rpc, {
    cwd: options.cwd,
    mcpServers: options.mcpServers,
    additionalDirectories: supportsExtra ? options.additionalDirectories : undefined,
    meta: options.meta,
  });
  return { sessionId: created.sessionId, state: created };
}

/** Best-effort ACP `session/close` before shutting down the child process. */
export async function closeAcpSession(
  rpc: AcpRpc,
  sessionId: string,
  label: string,
  timeoutMs: number = CLOSE_MS,
): Promise<void> {
  try {
    await rpc.request("session/close", { sessionId }, EmptyResult, timeoutMs);
  } catch {
    log.debug(`${label} session/close failed during shutdown`);
  }
}

/**
 * Spawns a short-lived ACP transport to fork `sessionId` in `cwd` via `session/fork`, closing the
 * forked session cleanly and returning its new conversation id.
 */
export async function runAcpFork(
  launch: AcpLaunch,
  options: {
    readonly sessionId: string;
    readonly cwd: string;
    readonly place: Place;
    readonly label: string;
    readonly forkSession?: ((
      rpc: AcpRpc,
      target: { readonly sessionId: string; readonly cwd: string },
    ) => Promise<string>) | undefined;
  },
): Promise<string> {
  const transport = openTransport(launch, options.place, options.cwd, options.label);
  const rpc = new AcpRpc(transport, {
    onNotification: () => {},
    onRequest: async () => await Promise.reject(new Error("Unexpected request in session/fork")),
    onExit: () => {},
  });
  try {
    const init = await initializeAcp(rpc);
    await authenticateAcp(rpc, launch, init);
    let forkedId: string;
    if (options.forkSession === undefined) {
      if (init.agentCapabilities?.sessionCapabilities?.fork === undefined) {
        throw new Error(`${options.label} doesn't advertise session/fork.`);
      }
      const forked = await forkAcpSession(rpc, { sessionId: options.sessionId, cwd: options.cwd });
      forkedId = forked.sessionId;
    } else {
      forkedId = await options.forkSession(rpc, { sessionId: options.sessionId, cwd: options.cwd });
    }
    if (init.agentCapabilities?.sessionCapabilities?.close !== undefined) {
      await closeAcpSession(rpc, forkedId, options.label);
    }
    return forkedId;
  } finally {
    await rpc.close();
  }
}
