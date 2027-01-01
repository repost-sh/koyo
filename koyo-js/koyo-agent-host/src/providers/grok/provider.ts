import { AcpProvider, type AcpProviderDeps } from "../acp/provider";
import { type Capabilities, NO_CAPABILITIES } from "../provider";
import { koyoSystemPrompt } from "../shared/prompts";
import { fetchGrokCommands, grokCatalog } from "./catalog";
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
  extractGrokMeta,
  GROK_INSTALL,
  GROK_NAME,
  GROK_SIGN_IN,
  grokAcpArgs,
  grokAuthMethod,
  grokDefaultMode,
  grokSessionMeta,
} from "./meta";
import {
  forkGrokSession,
  handleGrokRequest,
  setGrokModel,
  steerGrokTurn,
  syncGrokMode,
} from "./protocol";
import { GrokObserver } from "./subagents";
import { grokKoyoTool, mapGrokTool } from "./tools";

export const GROK_CAPABILITIES: Capabilities = {
  ...NO_CAPABILITIES,
  steer: true,
  resume: true,
  images: true,
  compact: true,
  plan: true,
  subagents: true,
  fork: true,
};

export type GrokDeps = AcpProviderDeps;

/** SpaceXSI provider driving `grok agent stdio` over ACP v1 JSON-RPC and `_x.ai/*` extensions. */
export class GrokProvider extends AcpProvider {
  constructor(deps: GrokDeps) {
    const account: { email: string | null; plan: string | null } = { email: null, plan: null };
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
      args: (spec) => grokAcpArgs(spec),
      pickAuthMethod: grokAuthMethod,
      authenticateMeta: { headless: true },
      onMeta: (meta) => {
        const info = extractGrokMeta(meta);
        if (info.email !== undefined) {
          account.email = info.email;
        }
        if (info.plan !== undefined) {
          account.plan = info.plan;
        }
      },
      account: () => (account.email === null && account.plan === null
        ? null
        : { email: account.email, plan: account.plan }),
      defaultMode: grokDefaultMode,
      forkSession: forkGrokSession,
      sessionHooks: {
        supportsSteering: () => true,
        sendSteer: steerGrokTurn,
        sessionMeta: grokSessionMeta,
        setModel: setGrokModel,
        syncMode: syncGrokMode,
        fetchCommands: fetchGrokCommands,
        koyoTool: grokKoyoTool,
        onCustomRequest: handleGrokRequest,
        mapTool: mapGrokTool,
        mapCatalog: grokCatalog,
        createObserver: (sink) => new GrokObserver(sink),
      },
      instructions: (config) => koyoSystemPrompt(config.koyoTools !== null),
      cli: {
        refusal: grokRefusal,
        resume: grokResume,
        ask: grokAsk,
        adds: grokAdds,
        own: grokOwn,
        prepare: prepareGrok,
        report: grokReport,
        isSetUp: grokIsSetUp,
        setUp: setUpGrok,
        instructions: grokCliInstructions,
      },
    }, deps);
  }
}
