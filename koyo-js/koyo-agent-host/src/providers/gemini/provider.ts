import { join } from "node:path";

import { AcpProvider, type AcpProviderDeps } from "../acp/provider";
import { type Capabilities, NO_CAPABILITIES } from "../provider";
import { type Env, findExecutable, homeOf } from "../shared/environment";

export const GEMINI_NAME = "Gemini CLI";
export const GEMINI_INSTALL = "npm install -g @google/gemini-cli";
export const GEMINI_SIGN_IN = "gemini";

export const GEMINI_CAPABILITIES: Capabilities = {
  ...NO_CAPABILITIES,
  resume: true,
  images: true,
};

/** External dependencies injected into `GeminiCliProvider` for unit tests. */
export type GeminiDeps = AcpProviderDeps;

/** Locates the `gemini` executable via settings override, login PATH, or standard install paths. */
export function findGemini(setting: string | null, env: Env): string | undefined {
  const home = homeOf(env);
  return findExecutable({
    label: "Gemini CLI",
    binary: "gemini",
    setting,
    env,
    extra: [
      "/opt/homebrew/bin/gemini",
      "/usr/local/bin/gemini",
      join(home, ".local", "bin", "gemini"),
      join(home, ".npm-global", "bin", "gemini"),
    ],
  });
}

/** Gemini CLI provider driving unmodified `gemini --acp` for Enterprise / paid API key users. */
export class GeminiCliProvider extends AcpProvider {
  constructor(deps: GeminiDeps = {}) {
    super({
      id: "gemini",
      name: GEMINI_NAME,
      capabilities: GEMINI_CAPABILITIES,
      installCommand: GEMINI_INSTALL,
      signInCommand: GEMINI_SIGN_IN,
      missingLaunchMessage: "Gemini CLI isn't installed. "
        + "Install `@google/gemini-cli`, then try again.",
      suspendedUrl: null,
      defaultFind: findGemini,
      configPath: (config) => config.geminiPath,
      args: () => ["--acp"],
    }, deps);
  }
}
