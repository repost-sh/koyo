import type {
  ModelUsage,
  SDKResultMessage,
  TerminalReason,
} from "@anthropic-ai/claude-agent-sdk";

import { log } from "../../log";
import type { Failure, Usage } from "../../protocol/model";
import { failureOf, type Outcome } from "../provider";
import type { ByWhose, Whose } from "../shared/whose";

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
  /** The final non-error assistant reply already emitted on `end_turn`, if any. */
  readonly answered: string | null;
  /** The latest real assistant text already emitted in this turn, if any. */
  readonly lastText: string | null;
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
/**
 * What a turn Claude refused to sign in for fails with where no account's token is given, by
 * whose copy runs: Koyo's, on a host, runs on the pool's account in use alone.
 */
const SIGN_IN: ByWhose<string> = {
  person: "Sign in to Claude again.",
  copy: "Add a Claude account in Settings → Accounts.",
};

/** What a turn fails with when Claude refuses the token of `account`, which was given. */
function refusedToken(account: string): string {
  return `Claude refused ${account}'s token. Replace it in Settings → Accounts.`;
}
const OVERLOADED = "Claude is overloaded right now. Try again in a moment.";

/**
 * How `result` ended its turn, in `whose` process started as `given`, the email of the account
 * whose token it was given, if any.
 */
export function classify(
  result: SDKResultMessage,
  signs: Signs,
  given: string | null,
  whose: Whose,
): Ending {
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
  if (signs.authFailed || status === 401) {
    return { outcome: "failed", failure: failureOf("auth", signIn(given, whose)) };
  }
  const known = knownFailure(result, signs, status);
  if (known !== null) {
    return { outcome: "failed", failure: known };
  }
  if (
    result.subtype === "success" && result.stop_reason === "end_turn"
    && status === null && matchesText(result.result, signs.answered)
  ) {
    const why = `is_error=${String(result.is_error)}, `
      + `terminal_reason=${result.terminal_reason ?? "none"}`;
    log.warn(`Claude result flagged failing after a completed answer (${why}).`);
    return { outcome: "completed", failure: null };
  }
  return {
    outcome: "failed",
    failure: failureOf("api", errorText(result, signs.lastText, status)),
  };
}

/**
 * What a turn Claude refused to sign in for fails with, in `whose` process started as `given`:
 * the account's token refused, or no token given.
 */
function signIn(given: string | null, whose: Whose): string {
  return given === null ? SIGN_IN[whose] : refusedToken(given);
}

function knownFailure(
  result: SDKResultMessage,
  signs: Signs,
  status: number | null,
): Failure | null {
  const reason = result.terminal_reason;
  if (signs.limited !== null || status === 429 || (reason !== undefined && LIMITING.has(reason))) {
    return failureOf("usage_limit", LIMITED, { retryAt: signs.limited?.retryAt ?? null });
  }
  if (signs.overloaded || status === 529) {
    return failureOf("overloaded", OVERLOADED);
  }
  return null;
}

/** Whether `result` is non-empty and matches an assistant text already emitted in this turn. */
function matchesText(result: string, emitted: string | null): boolean {
  if (emitted === null) {
    return false;
  }
  const trimmed = result.trim();
  return trimmed !== "" && trimmed === emitted.trim();
}

function resultLines(
  result: SDKResultMessage,
  lastText: string | null,
): readonly string[] {
  if (result.subtype !== "success") {
    return result.errors;
  }
  return matchesText(result.result, lastText) ? [] : [result.result];
}

/** What the result says went wrong, without the CLI's diagnostic lines or an echoed answer. */
function errorText(
  result: SDKResultMessage,
  lastText: string | null,
  status: number | null,
): string {
  const lines = resultLines(result, lastText);
  const said = lines
    .flatMap((line) => line.split("\n"))
    .filter((line) => !line.startsWith("[ede_diagnostic]") && line.trim() !== "")
    .join("\n");
  if (said !== "") {
    return said;
  }
  if (status !== null) {
    return `Claude's API answered with HTTP ${String(status)}.`;
  }
  const reason = result.terminal_reason;
  if (reason !== undefined && reason !== "completed") {
    return `Claude stopped: ${reason.replaceAll("_", " ")}.`;
  }
  if (result.subtype !== "success") {
    return `Claude stopped: ${result.subtype.replaceAll("_", " ")}.`;
  }
  return "Claude stopped with an error.";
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
