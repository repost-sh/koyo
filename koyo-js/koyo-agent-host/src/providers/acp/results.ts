import { errorMessage } from "../../log";
import type { AccountLimits, LimitStatus, LimitWindow } from "../../protocol/limits";
import type { Failure, ProviderId, Usage } from "../../protocol/model";
import { failureOf } from "../provider";
import { RpcError } from "./rpc";
import type { TokenUsage, UsageUpdate } from "./schema";

const AUTH_ERROR_CODE = -32000;
const AUTH_ERROR_PATTERN = /authentication required|unauthenticated|401\b/iu;
const QUOTA_ERROR_PATTERN = /429\b|resource_exhausted|quota|rate.?limit/iu;
const BROKEN_CHECKPOINT_PATTERN = /context summarization:\s*checkpoint step \d+ failed/iu;

/** Converts ACP `usage_update` or `PromptResult.usage` into Koyo `Usage`. */
export function usageFromAcp(
  usage: TokenUsage | undefined,
  update?: UsageUpdate,
): Usage {
  const source = usage ?? update?.usage;
  return {
    inputTokens: Math.trunc(source?.inputTokens ?? 0),
    outputTokens: Math.trunc(source?.outputTokens ?? 0),
    cacheReadTokens: Math.trunc(source?.cachedReadTokens ?? 0),
    cacheCreationTokens: Math.trunc(source?.cachedWriteTokens ?? 0),
    costUsd: update?.cost?.amount ?? null,
    contextTokens: update?.used === undefined ? null : Math.trunc(update.used),
    contextWindow: update?.size === undefined ? null : Math.trunc(update.size),
  };
}

/** Threshold-based `LimitStatus` for a normalized utilization ratio (`0..1+`). */
export function statusForUtilization(utilization: number): LimitStatus {
  if (utilization >= 1) {
    return "rejected";
  }
  return utilization >= 0.8 ? "allowed_warning" : "allowed";
}

/** Builds a normalized `LimitWindow` from utilization or remaining fraction and reset timestamp. */
export function limitWindowFrom(bucket: {
  readonly utilization?: number | undefined;
  readonly remainingFraction?: number | undefined;
  readonly resetsAt?: string | undefined;
}): LimitWindow | null {
  const resetMs = bucket.resetsAt === undefined ? Number.NaN : Date.parse(bucket.resetsAt);
  if (Number.isNaN(resetMs)) {
    return null;
  }
  const utilization = bucket.utilization
    ?? (bucket.remainingFraction === undefined ? undefined : 1 - bucket.remainingFraction);
  if (utilization === undefined) {
    return null;
  }
  const clamped = Math.max(0, utilization);
  return {
    utilization: clamped,
    resetsAt: new Date(resetMs).toISOString(),
    status: statusForUtilization(clamped),
  };
}

/** Assembles vendor-neutral `AccountLimits`, picking the highest-utilization window as primary. */
export function accountLimitsFromWindows(
  provider: ProviderId,
  windows: { readonly fiveHour: LimitWindow | null; readonly sevenDay: LimitWindow | null },
): AccountLimits | null {
  const { fiveHour, sevenDay } = windows;
  const primary = fiveHour === null
    || (sevenDay !== null && sevenDay.utilization > fiveHour.utilization)
    ? sevenDay
    : fiveHour;
  if (primary === null) {
    return null;
  }
  return {
    provider,
    account: null,
    status: primary.status ?? statusForUtilization(primary.utilization),
    window: primary === fiveHour ? "five_hour" : "seven_day",
    utilization: primary.utilization,
    resetsAt: primary.resetsAt,
    fiveHour,
    sevenDay,
    scopes: [],
    claimed: null,
    model: null,
  };
}

/** Whether `error` indicates ACP authentication is required or expired. */
export function isAcpAuthError(error: unknown, message: string = errorMessage(error)): boolean {
  const code = error instanceof RpcError ? error.code : null;
  return code === AUTH_ERROR_CODE || AUTH_ERROR_PATTERN.test(message);
}

/** Whether `message` is a non-quota checkpoint failure that breaks session resume. */
export function isBrokenCheckpointError(message: string): boolean {
  return BROKEN_CHECKPOINT_PATTERN.test(message) && !QUOTA_ERROR_PATTERN.test(message);
}

/** Classifies an ACP RPC or turn failure into Koyo's `Failure` taxonomy. */
export function classifyAcpFailure(
  error: unknown,
  context: { readonly providerName: string; readonly suspendedUrl: string | null },
): Failure {
  const message = errorMessage(error);
  if (isAcpAuthError(error, message)) {
    return failureOf("auth", `Sign in to ${context.providerName} again.`);
  }
  if (/permission_denied|403\b|suspend|terms of service|violat/iu.test(message)) {
    const extracted = /https:\/\/[^\s)"'>]+/u.exec(message)?.[0]?.replace(/[.,;:!?]+$/u, "");
    return failureOf("suspended", message, { actionUrl: extracted ?? context.suspendedUrl });
  }
  if (QUOTA_ERROR_PATTERN.test(message)) {
    return failureOf("usage_limit", `${context.providerName}'s usage limit is reached.`, {
      retryAt: parseRetryAt(message),
    });
  }
  if (isBrokenCheckpointError(message)) {
    return failureOf(
      "api",
      `${context.providerName} couldn't summarize this conversation, so its saved session was `
      + "reset. Send your message again to continue in a fresh session.",
    );
  }
  if (/503\b|529\b|unavailable|overloaded/iu.test(message)) {
    return failureOf("overloaded", `${context.providerName} is overloaded right now. Try again.`);
  }
  return failureOf("api", message);
}

/** Extracts an ISO reset timestamp from a 429 error string when present. */
export function parseRetryAt(message: string, nowMs: number = Date.now()): string | null {
  const iso = /\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?Z/u.exec(message)?.[0];
  if (iso !== undefined) {
    const parsedMs = Date.parse(iso);
    if (!Number.isNaN(parsedMs)) {
      return new Date(parsedMs).toISOString();
    }
  }
  const seconds = /retry(?:\s+after|\s+in)?\s+(\d+)\s*s/iu.exec(message)?.[1];
  return seconds === undefined
    ? null
    : new Date(nowMs + Number.parseInt(seconds, 10) * 1000).toISOString();
}
