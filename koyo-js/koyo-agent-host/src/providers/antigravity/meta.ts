import { z } from "zod";

import type { AccountLimits, LimitWindow } from "../../protocol/limits";
import { brief } from "../../setup/brief";
import { accountLimitsFromWindows, limitWindowFrom } from "../acp/results";
import type {
  InitializeResult,
  Meta,
  PermissionOption,
  ToolCallPayload,
} from "../acp/schema";
import type { SessionSpec } from "../provider";
import { fieldsOf } from "../shared/bounds";
import { versionAtLeast } from "../shared/environment";
import { koyoSystemPrompt } from "../shared/prompts";

export const ANTIGRAVITY_NAME = "Google Antigravity";
export const ANTIGRAVITY_INSTALL = "curl -fsSL https://antigravity.google/install.sh | bash";
export const ANTIGRAVITY_SIGN_IN = "agy acp --login";
export const ANTIGRAVITY_APPEAL_URL = "https://support.google.com/accounts/contact/disabled2";
const UPDATE_MESSAGE = "Update Antigravity CLI (agy update) to 1.5.1+ for full model access.";

/**
 * Which of `agy acp`'s MCP servers is the chat's Koyo. `agy acp` lists a session's own server as
 * `koyo_<hex>`, beside any the person set up in `agy` themselves, one named `koyo` maybe among
 * them, which reaches Koyo as a client from outside; and it has no way to leave theirs out of
 * one session.
 */
const ACP_WHICH_SERVER =
  "This chat's koyo MCP server is the one listed as `koyo_<hex>`, with 8 hex characters. Call "
  + "Koyo's tools on it, never on one named plain `koyo`, which is the person's own.";

/** Builds Koyo's system prompt for an Antigravity ACP chat. */
export function antigravitySystemPrompt(tools: boolean): string {
  return koyoSystemPrompt(tools, tools ? ACP_WHICH_SERVER : null);
}

const AntigravityTierObject = z.object({
  name: z.string().min(1).optional(),
  id: z.string().min(1).optional(),
});

const AntigravityTier = z.union([z.string().min(1), AntigravityTierObject, z.boolean()]);

const AntigravityMetaSection = z.object({
  tier: AntigravityTier.optional(),
  email: z.string().min(1).optional(),
  systemPrompt: z.object({ append: z.boolean().optional() }).optional(),
  quota: z.unknown().optional(),
});

const QuotaBucket = z.object({
  remaining_fraction: z.number().min(0).max(1).optional(),
  utilization: z.number().nonnegative().optional(),
  reset_time: z.string().optional(),
  resetsAt: z.string().optional(),
});

const AntigravityQuota = z.object({
  "gemini-5h": QuotaBucket.optional(),
  "gemini-weekly": QuotaBucket.optional(),
  "five_hour": QuotaBucket.optional(),
  "seven_day": QuotaBucket.optional(),
});

/** Extracted Antigravity-specific metadata from ACP `_meta` objects. */
export interface AntigravityMetaInfo {
  readonly tier: string | undefined;
  readonly email: string | undefined;
  readonly systemPromptAppend: boolean;
}

const EMPTY_META: AntigravityMetaInfo = {
  tier: undefined,
  email: undefined,
  systemPromptAppend: false,
};

/** Reads Antigravity tier, email, and `systemPrompt.append` capability from an ACP `_meta`. */
export function extractAntigravityMeta(meta: Meta | undefined): AntigravityMetaInfo {
  const raw = meta?.["antigravity"];
  if (raw === undefined) {
    return EMPTY_META;
  }
  const parsed = AntigravityMetaSection.safeParse(raw);
  if (!parsed.success) {
    return EMPTY_META;
  }
  return {
    tier: tierName(parsed.data.tier),
    email: parsed.data.email,
    systemPromptAppend: parsed.data.systemPrompt?.append === true,
  };
}

function tierName(tier: z.infer<typeof AntigravityTier> | undefined): string | undefined {
  if (typeof tier === "string") {
    return tier;
  }
  if (typeof tier === "object") {
    return tier.name ?? tier.id;
  }
  return undefined;
}

/**
 * Builds `_meta.antigravity.systemPrompt.append` when the `agy` server advertises support,
 * including Koyo's instructions while enabled and the chat's brief whenever one is set.
 */
export function antigravitySessionMeta(
  init: InitializeResult,
  spec: SessionSpec,
): Meta | undefined {
  const supported = extractAntigravityMeta(init.agentCapabilities?._meta).systemPromptAppend
    || extractAntigravityMeta(init._meta).systemPromptAppend;
  if (!supported) {
    return undefined;
  }
  const parts = [
    ...(spec.instructions ? [antigravitySystemPrompt(spec.koyoTools !== null)] : []),
    ...(spec.brief === null ? [] : [brief(spec.brief)]),
  ];
  return parts.length === 0
    ? undefined
    : { antigravity: { systemPrompt: { append: parts.join("\n\n") } } };
}

/** Forward-compatible native ACP quota extractor (`google-antigravity/antigravity-cli#1968`). */
export function antigravityExtractLimits(meta: Meta): AccountLimits | null {
  const rawQuota = fieldsOf(meta["antigravity"])["quota"] ?? meta["quota"];
  if (rawQuota === undefined) {
    return null;
  }
  const parsed = AntigravityQuota.safeParse(rawQuota);
  if (!parsed.success) {
    return null;
  }
  return accountLimitsFromWindows("antigravity", {
    fiveHour: bucketToWindow(parsed.data["gemini-5h"] ?? parsed.data.five_hour),
    sevenDay: bucketToWindow(parsed.data["gemini-weekly"] ?? parsed.data.seven_day),
  });
}

function bucketToWindow(bucket: z.infer<typeof QuotaBucket> | undefined): LimitWindow | null {
  return bucket === undefined
    ? null
    : limitWindowFrom({
        utilization: bucket.utilization,
        remainingFraction: bucket.remaining_fraction,
        resetsAt: bucket.reset_time ?? bucket.resetsAt,
      });
}

/** Antigravity sends user-facing questions as `session/request_permission` with `interaction_*`. */
export function isAntigravityInteraction(toolCall: ToolCallPayload): boolean {
  return toolCall.toolCallId.startsWith("interaction_");
}

/** Reads `agy.security.warning` from an ACP permission option's `_meta`, if present. */
export function antigravityOptionWarning(option: PermissionOption): string | null {
  const warning = option._meta?.["agy.security.warning"];
  return typeof warning === "string" && warning.trim() !== "" ? warning.trim() : null;
}

/** Antigravity CLI >= 1.5.0 supports live prompt steering during a running turn. */
export function antigravitySupportsSteering(init: InitializeResult): boolean {
  return versionAtLeast(init.agentInfo?.version, 1, 5, 0);
}

/** Advises upgrading `agy` when older than 1.5.1 (which unlocked open model access). */
export function antigravityVersionWarning(version: string | null): string | null {
  return version === null || versionAtLeast(version, 1, 5, 1) ? null : UPDATE_MESSAGE;
}
