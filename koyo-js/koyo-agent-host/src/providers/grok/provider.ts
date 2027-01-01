import { AcpProvider, type AcpProviderDeps } from "../acp/provider";
import { type Capabilities, NO_CAPABILITIES } from "../provider";
import {
  grokAdds,
  grokAsk,
  grokCliInstructions,
  grokIsSetUp,
  grokOwn,
  grokRefusal,
  grokReport,
  grokResume,
  prepareGrok,
  setUpGrok,
} from "./cli";
import {
  GROK_INSTALL,
  GROK_NAME,
  GROK_SIGN_IN,
  grokAcpArgs,
  grokAuthMethod,
  grokSystemPrompt,
} from "./meta";

export const GROK_CAPABILITIES: Capabilities = {
  ...NO_CAPABILITIES,
  resume: true,
  images: true,
  compact: true,
  plan: true,
};

export type GrokDeps = AcpProviderDeps;

export class GrokProvider extends AcpProvider {
  constructor(deps: GrokDeps) {
    super({
      id: "grok",
      name: GROK_NAME,
      capabilities: GROK_CAPABILITIES,
      briefs: true,
      installCommand: GROK_INSTALL,
      signInCommand: GROK_SIGN_IN,
      missing: {
        person: "SpaceXSI isn't installed.",
        copy: "Koyo doesn't put SpaceXSI on hosts: its installer can't install the "
          + "version on the Mac this host was added from, only the latest.",
      },
      missingLaunchMessage: {
        person: "SpaceXSI isn't installed. Install `grok`, then try again.",
        copy: "SpaceXSI isn't installed here. Koyo doesn't put it on hosts: its "
          + "installer can't install the version on the Mac this host was added from, only the "
          + "latest.",
      },
      suspendedUrl: null,
      args: () => grokAcpArgs(),
      pickAuthMethod: grokAuthMethod,
      authenticateMeta: { headless: true },
      sessionHooks: {
        sessionMeta: (_init, spec) => ({
          rules: grokSystemPrompt(spec.koyoTools !== null),
        }),
      },
      instructions: (config) => grokSystemPrompt(config.koyoTools !== null),
      cli: {
        refusal: grokRefusal,
        resume: grokResume,
        ask: grokAsk,
        adds: grokAdds,
        own: grokOwn,
        prepare: async () => {
          await prepareGrok();
        },
        report: grokReport,
        isSetUp: async () => await grokIsSetUp(),
        setUp: async () => {
          await setUpGrok();
        },
        instructions: grokCliInstructions,
      },
    }, deps);
  }
}
