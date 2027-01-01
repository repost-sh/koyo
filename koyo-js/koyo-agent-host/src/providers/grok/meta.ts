import type { InitializeResult } from "../acp/schema";
import { koyoSystemPrompt } from "../shared/prompts";

export const GROK_NAME = "SpaceXSI";
export const GROK_INSTALL = "curl -fsSL https://x.ai/cli/unified/install.sh | bash";
export const GROK_SIGN_IN = "grok login";

export const GROK_AUTH_CACHED = "cached_token";

export function grokAuthMethod(init: InitializeResult): string | null {
  const offered = init.authMethods ?? [];
  return offered.some((method) => method.id === GROK_AUTH_CACHED) ? GROK_AUTH_CACHED : null;
}

export function grokAcpArgs(): readonly string[] {
  return ["--no-auto-update", "agent", "--no-leader", "stdio"];
}

export function grokSystemPrompt(tools: boolean): string {
  return koyoSystemPrompt(tools);
}
