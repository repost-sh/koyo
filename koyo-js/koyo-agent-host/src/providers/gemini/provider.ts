import { AcpProvider, type AcpProviderDeps } from "../acp/provider";
import { type Capabilities, NO_CAPABILITIES } from "../provider";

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

/** Gemini CLI provider driving unmodified `gemini --acp` for Enterprise / paid API key users. */
export class GeminiCliProvider extends AcpProvider {
  constructor(deps: GeminiDeps) {
    super({
      id: "gemini",
      name: GEMINI_NAME,
      capabilities: GEMINI_CAPABILITIES,
      installCommand: GEMINI_INSTALL,
      signInCommand: GEMINI_SIGN_IN,
      missing: {
        person: "Gemini CLI isn't installed.",
        copy: "Koyo doesn't put Gemini CLI on hosts: it can't keep it from updating itself.",
      },
      missingLaunchMessage: {
        person: "Gemini CLI isn't installed. Install `@google/gemini-cli`, then try again.",
        copy: "Gemini CLI isn't installed here. Koyo doesn't put it on hosts: it can't keep it "
          + "from updating itself.",
      },
      suspendedUrl: null,
      args: () => ["--acp"],
    }, deps);
  }
}
