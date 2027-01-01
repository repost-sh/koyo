import { join } from "node:path";

import { z } from "zod";

import { brief } from "../../setup/brief";
import type { InitializeResult, Meta } from "../acp/schema";
import type { SessionSpec } from "../provider";
import { type Env, homeOf } from "../shared/environment";
import { koyoSystemPrompt } from "../shared/prompts";

export const GROK_NAME = "SpaceXSI";
export const GROK_INSTALL = "curl -fsSL https://x.ai/cli/unified/install.sh | bash";
export const GROK_SIGN_IN = "grok login";
export const GROK_AUTH_CACHED = "cached_token";
/** Arguments starting `grok` as an isolated stdio ACP agent without auto-updating. */
export const GROK_ACP_ARGS: readonly string[] = [
  "--no-auto-update",
  "agent",
  "--no-leader",
  "stdio",
];

const GrokAccountMeta = z.object({
  email: z.string().min(1).optional(),
  subscription_tier: z.string().min(1).optional(),
});

/** Extracted Grok account metadata from ACP `authenticate` `_meta`. */
export interface GrokAccountMetaInfo {
  readonly email: string | undefined;
  readonly plan: string | undefined;
}

const EMPTY_ACCOUNT: GrokAccountMetaInfo = { email: undefined, plan: undefined };

/** Picks `cached_token` only when `initialize` advertises it, so signed-out CLIs fail cleanly. */
export function grokAuthMethod(init: InitializeResult): string | null {
  const offered = init.authMethods ?? [];
  return offered.some((method) => method.id === GROK_AUTH_CACHED) ? GROK_AUTH_CACHED : null;
}

/** Builds `_meta.rules` for `session/new`, respecting `spec.instructions` and `spec.brief`. */
export function grokSessionMeta(_init: InitializeResult, spec: SessionSpec): Meta | undefined {
  const parts = [
    ...(spec.instructions ? [koyoSystemPrompt(spec.koyoTools !== null)] : []),
    ...(spec.brief === null ? [] : [brief(spec.brief)]),
  ];
  return parts.length === 0 ? undefined : { rules: parts.join("\n\n") };
}

/** Extracts account email and subscription tier from Grok's ACP `_meta`. */
export function extractGrokMeta(meta: Meta | undefined): GrokAccountMetaInfo {
  if (meta === undefined) {
    return EMPTY_ACCOUNT;
  }
  const parsed = GrokAccountMeta.safeParse(meta);
  return parsed.success
    ? { email: parsed.data.email, plan: parsed.data.subscription_tier }
    : EMPTY_ACCOUNT;
}

/** Resolves Grok's home directory (`$GROK_HOME` or `~/.grok`). */
export function grokHomeDir(env: Env): string {
  const configured = env["GROK_HOME"];
  return configured === undefined || configured.trim() === ""
    ? join(homeOf(env), ".grok")
    : configured;
}

/** Resolves the on-disk session directory Grok writes for `sessionId` in `cwd`. */
export function grokSessionDir(home: string, cwd: string, sessionId: string): string {
  return join(home, "sessions", encodeURIComponent(cwd), sessionId);
}
