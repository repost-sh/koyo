import { z } from "zod";

import { log } from "../../log";
import type { Place } from "../../place/place";
import { HOST_VERSION } from "../../protocol/build";
import type { Mode } from "../../protocol/model";
import type { SessionChange } from "../provider";
import type { Env } from "../shared/environment";
import {
  acpValueForEffort,
  findEffortOption,
  findModelOption,
  withOptionValue,
} from "./mapping";
import { type AcpRpc, type AcpTransport, RpcError, spawnTransport } from "./rpc";
import {
  type AcpMcpServer,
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
    },
    clientInfo: { name: "koyo", title: "Koyo", version: String(HOST_VERSION) },
  }, InitializeResult, timeoutMs);
}

/** Authenticates the ACP peer with `authMethodId` when requested and offered by `init`. */
export async function authenticateAcp(
  rpc: AcpRpc,
  authMethodId: string | null | undefined,
  init: InitializeResult,
  timeoutMs: number = HANDSHAKE_MS,
): Promise<void> {
  if (authMethodId === null || authMethodId === undefined) {
    return;
  }
  const offered = init.authMethods ?? [];
  if (offered.length > 0 && !offered.some((method) => method.id === authMethodId)) {
    return;
  }
  await rpc.request("authenticate", { methodId: authMethodId }, EmptyResult, timeoutMs);
}

/** Calls ACP `session/new` with optional vendor `_meta`. */
export async function createAcpSession(
  rpc: AcpRpc,
  options: {
    readonly cwd: string;
    readonly mcpServers: readonly AcpMcpServer[];
    readonly meta?: Meta | undefined;
    readonly timeoutMs?: number | undefined;
  },
): Promise<SessionNewResult> {
  return await rpc.request("session/new", {
    cwd: options.cwd,
    mcpServers: options.mcpServers,
    ...(options.meta === undefined ? {} : { _meta: options.meta }),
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

/** Applies model, effort and native `auto` mode changes onto an open ACP session. */
export async function applyAcpChange(
  rpc: AcpRpc,
  state: {
    readonly sessionId: string;
    readonly configOptions: readonly ConfigOption[];
    readonly availableModes: readonly string[];
    readonly nativeAutoActive: boolean;
  },
  change: SessionChange,
): Promise<{
  readonly configOptions: ConfigOption[];
  readonly optionsChanged: boolean;
  readonly nativeAutoActive: boolean;
}> {
  let options = [...state.configOptions];
  let optionsChanged = false;
  if (change.model !== undefined && change.model !== null) {
    const modelOpt = findModelOption(options);
    if (modelOpt !== undefined && modelOpt.currentValue !== change.model) {
      options = await setAcpConfigOption(rpc, state.sessionId, options, {
        option: modelOpt,
        value: change.model,
      });
      optionsChanged = true;
    }
  }
  if (change.effort !== undefined && change.effort !== null) {
    const effortOpt = findEffortOption(options);
    const value = effortOpt === undefined ? undefined : acpValueForEffort(change.effort, effortOpt);
    if (effortOpt !== undefined && value !== undefined && effortOpt.currentValue !== value) {
      options = await setAcpConfigOption(rpc, state.sessionId, options, {
        option: effortOpt,
        value,
      });
      optionsChanged = true;
    }
  }
  let nativeAutoActive = state.nativeAutoActive;
  if (change.permission !== undefined) {
    nativeAutoActive = await syncNativeMode(
      rpc,
      state.sessionId,
      { availableModes: state.availableModes, current: nativeAutoActive },
      change.permission,
    );
  }
  return { configOptions: options, optionsChanged, nativeAutoActive };
}

async function syncNativeMode(
  rpc: AcpRpc,
  sessionId: string,
  state: { readonly availableModes: readonly string[]; readonly current: boolean },
  mode: Mode | null,
): Promise<boolean> {
  if (!state.availableModes.includes("auto")) {
    return state.current;
  }
  const wantAuto = mode === "auto";
  if (wantAuto === state.current) {
    return state.current;
  }
  const modeId = wantAuto ? "auto" : "default";
  if (!state.availableModes.includes(modeId)) {
    return state.current;
  }
  await rpc.request("session/set_mode", { sessionId, modeId }, EmptyResult, HANDSHAKE_MS);
  return wantAuto;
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
  const created = await createAcpSession(rpc, {
    cwd: options.cwd,
    mcpServers: options.mcpServers,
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
