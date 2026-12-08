import type {
  ModelUsage,
  SDKResultMessage,
  TerminalReason,
} from "@anthropic-ai/claude-agent-sdk";

import type { Failure, Usage } from "../../protocol/model";
import { failureOf, type Outcome } from "../provider";
import { type ByWhose, whose } from "../shared/whose";

/** What Claude Code holds back of a model's window before it compacts (pitfall 38). */
const COMPACT_RESERVE = 33_000;

/** What the turn's other frames said that bears on how it ended. */
export interface Signs {
  /** An assistant frame said the login failed. */
  readonly authFailed: boolean;
  /** An assistant frame said the API was overloaded. */
  readonly overloaded: boolean;
  /** A usage limit was hit; when it resets, if a rate-limit event said. */
  readonly limited: { readonly retryAt: string | null } | null;
  /** The person asked the turn to stop. */
  readonly interrupted: boolean;
}

export interface Ending {
  readonly outcome: Outcome;
  readonly failure: Failure | null;
}

/** The terminal reasons that fail a run, whatever the result's subtype. */
const FAILING: ReadonlySet<TerminalReason> = new Set<TerminalReason>([
  "api_error",
  "malformed_tool_use_exhausted",
  "budget_exhausted",
  "structured_output_retry_exhausted",
  "tool_deferred_unavailable",
  "turn_setup_failed",
  "blocking_limit",
  "rapid_refill_breaker",
  "prompt_too_long",
  "image_error",
  "model_error",
]);

const LIMITING: ReadonlySet<TerminalReason> = new Set<TerminalReason>([
  "blocking_limit",
  "rapid_refill_breaker",
]);

/** What a usage limit reads, as a notice when it's hit and as the failure it ends a turn in. */
export const LIMITED = "Claude's usage limit is reached.";
/** What a turn Claude refused to sign in for fails with, by whose copy runs (docs/hosts.md 5.2). */
const SIGN_IN: ByWhose<string> = {
  /** The person's own, which they sign in to. */
  person: "Sign in to Claude again.",
  /**
   * Koyo's copy, on a host, which runs on the account's token for hosts alone, which Settings →
   * Accounts on a device with Koyo's window takes.
   */
  copy: "Claude refused your Claude account's token for hosts, which Claude Code here runs on. "
    + "Give the account a new one in Settings → Accounts on a computer with Koyo's window.",
};
const OVERLOADED = "Claude is overloaded right now. Try again in a moment.";

/** How `result` ended its turn, on a host if `onHost`. */
export function classify(result: SDKResultMessage, signs: Signs, onHost: boolean): Ending {
  const reason = result.terminal_reason;
  if (reason === "aborted_streaming" || reason === "aborted_tools") {
    return { outcome: "interrupted", failure: null };
  }
  const status = result.subtype === "success" ? result.api_error_status ?? null : null;
  const failing = result.is_error || result.subtype !== "success" || status === 429
    || status === 529 || (reason !== undefined && FAILING.has(reason));
  if (!failing) {
    return { outcome: "completed", failure: null };
  }
  if (signs.interrupted && result.subtype === "error_during_execution") {
    return { outcome: "interrupted", failure: null };
  }
  return { outcome: "failed", failure: failure(result, signs, status, onHost) };
}

function failure(
  result: SDKResultMessage,
  signs: Signs,
  status: number | null,
  onHost: boolean,
): Failure {
  if (signs.authFailed || status === 401) {
    return failureOf("auth", SIGN_IN[whose(onHost)]);
  }
  const reason = result.terminal_reason;
  if (signs.limited !== null || status === 429 || (reason !== undefined && LIMITING.has(reason))) {
    return failureOf("usage_limit", LIMITED, { retryAt: signs.limited?.retryAt ?? null });
  }
  if (signs.overloaded || status === 529) {
    return failureOf("overloaded", OVERLOADED);
  }
  return failureOf("api", errorText(result));
}

/** What the result says went wrong, without the CLI's diagnostic lines. */
function errorText(result: SDKResultMessage): string {
  const lines = result.subtype === "success" ? [result.result] : result.errors;
  const said = lines
    .flatMap((line) => line.split("\n"))
    .filter((line) => !line.startsWith("[ede_diagnostic]") && line.trim() !== "")
    .join("\n");
  if (said !== "") {
    return said;
  }
  const reason = result.terminal_reason ?? result.subtype;
  return `Claude stopped: ${reason.replaceAll("_", " ")}.`;
}

/** The context window of the turn's model, less what's held back for compacting. */
export function compactPoint(
  modelUsage: Readonly<Record<string, ModelUsage>>,
  model: string | null,
): number | null {
  const entries = Object.entries(modelUsage);
  const own = entries.find(([name]) => name === model)?.[1];
  const window = own?.contextWindow
    ?? Math.max(0, ...entries.map(([, usage]) => usage.contextWindow));
  return window > COMPACT_RESERVE ? window - COMPACT_RESERVE : null;
}

/** What a turn used, from its result: tokens and cost, and the context as it stands. */
export function resultUsage(
  result: SDKResultMessage,
  context: { readonly tokens: number | null; readonly window: number | null },
): Usage {
  const { usage } = result;
  return {
    inputTokens: usage.input_tokens,
    outputTokens: usage.output_tokens,
    cacheReadTokens: usage.cache_read_input_tokens,
    cacheCreationTokens: usage.cache_creation_input_tokens,
    costUsd: result.total_cost_usd,
    contextTokens: context.tokens,
    contextWindow: context.window,
  };
}

/** Two usages of one run, as one: a turn a steer continued ends with a result of each. */
export function summed(before: Usage | null, after: Usage): Usage {
  if (before === null) {
    return after;
  }
  return {
    inputTokens: before.inputTokens + after.inputTokens,
    outputTokens: before.outputTokens + after.outputTokens,
    cacheReadTokens: before.cacheReadTokens + after.cacheReadTokens,
    cacheCreationTokens: before.cacheCreationTokens + after.cacheCreationTokens,
    costUsd: before.costUsd === null || after.costUsd === null
      ? after.costUsd
      : before.costUsd + after.costUsd,
    contextTokens: after.contextTokens,
    contextWindow: after.contextWindow,
  };
}
