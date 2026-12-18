import type { SDKRateLimitInfo } from "@anthropic-ai/claude-agent-sdk";
import { z } from "zod";

import {
  type AccountLimits,
  LimitStatus,
  type LimitWindow,
  type UsageScope,
} from "../../protocol/limits";

const Window = z.object({
  utilization: z.number().nonnegative(),
  resetsAt: z.number().positive(),
  status: LimitStatus.optional().catch(undefined),
});

const Windows = z.object({
  five_hour: Window.optional().catch(undefined),
  seven_day: Window.optional().catch(undefined),
});

/** A limit of some models alone, as Claude's `anthropic-ratelimit-unified-usage-scopes` says it. */
const Scope = z.object({
  utilization: z.number().nonnegative(),
  resets_at: z.number().positive(),
});
type Scope = z.infer<typeof Scope>;

/**
 * The limits of some models alone, as Claude Code says them (`usageScopes`): the one the reply's
 * use counted toward, if any, and the others by id.
 */
const Scopes = z.object({
  claimed: Scope.extend({ usage_scope: z.string() }).optional().catch(undefined),
  others: z.record(z.string(), Scope.optional().catch(undefined)).optional().catch(undefined),
});

/** Epoch seconds as the protocol's time. */
function iso(seconds: number): string {
  return new Date(seconds * 1000).toISOString();
}

function window(raw: z.infer<typeof Window> | undefined): LimitWindow | null {
  return raw === undefined
    ? null
    : { utilization: raw.utilization, resetsAt: iso(raw.resetsAt), status: raw.status ?? null };
}

function scope(id: string, raw: Scope): UsageScope {
  return { id, utilization: raw.utilization, resetsAt: iso(raw.resets_at) };
}

/**
 * The limits of some models alone that `info` says, by id, and which of them the reply's use
 * counted toward, if it says one did.
 */
function usageScopes(info: SDKRateLimitInfo): Pick<AccountLimits, "scopes" | "claimed"> {
  const said = "usageScopes" in info ? info.usageScopes : undefined;
  const parsed = Scopes.safeParse(said ?? {});
  const { claimed, others } = parsed.success ? parsed.data : {};
  const byId = new Map<string, UsageScope>();
  for (const [id, raw] of Object.entries(others ?? {})) {
    if (raw !== undefined) {
      byId.set(id, scope(id, raw));
    }
  }
  if (claimed !== undefined) {
    byId.set(claimed.usage_scope, scope(claimed.usage_scope, claimed));
  }
  return {
    scopes: [...byId.values()].toSorted((one, other) => one.id.localeCompare(other.id)),
    claimed: claimed?.usage_scope ?? null,
  };
}

/**
 * `info` as the protocol's limits, of `account`, which the process that said them runs as, the
 * reply they came with given by `model`, the name of the model that replied, when it's known.
 */
export function accountLimits(
  info: SDKRateLimitInfo,
  account: string | null,
  model: string | null,
): AccountLimits {
  const unified = "unifiedWindows" in info ? info.unifiedWindows : undefined;
  const parsed = Windows.safeParse(unified ?? {});
  const windows = parsed.success ? parsed.data : {};
  const utilization = info.utilization;
  return {
    provider: "claude",
    account,
    status: info.status,
    window: info.rateLimitType ?? null,
    utilization: utilization !== undefined && utilization >= 0 ? utilization : null,
    resetsAt: info.resetsAt === undefined ? null : iso(info.resetsAt),
    fiveHour: window(windows.five_hour),
    sevenDay: window(windows.seven_day),
    ...usageScopes(info),
    model,
  };
}
