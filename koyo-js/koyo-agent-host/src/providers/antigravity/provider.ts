import type { AntigravityProfileConfig } from "../../protocol/methods";
import { AcpProvider, type AcpProviderDeps } from "../acp/provider";
import { type Capabilities, NO_CAPABILITIES } from "../provider";
import type { Env } from "../shared/environment";
import { antigravityCatalog } from "./catalog";
import {
  antigravityAdds,
  antigravityAsk,
  antigravityCliInstructions,
  antigravityIsSetUp,
  antigravityOwn,
  antigravityRefusal,
  antigravityReport,
  antigravityResume,
  prepareAntigravity,
  setUpAntigravity,
} from "./cli";
import { parseAntigravityElicitation } from "./elicitation";
import {
  antigravityArgs,
  antigravityAuthMethodId,
  prepareAntigravityProfile,
} from "./environment";
import {
  ANTIGRAVITY_APPEAL_URL,
  ANTIGRAVITY_INSTALL,
  ANTIGRAVITY_NAME,
  ANTIGRAVITY_SIGN_IN,
  antigravityExtractLimits,
  antigravityOptionWarning,
  antigravitySessionMeta,
  antigravitySupportsSteering,
  antigravitySystemPrompt,
  antigravityVersionWarning,
  extractAntigravityMeta,
  isAntigravityInteraction,
} from "./meta";
import { AntigravityObserver } from "./subagents";
import { antigravityKoyoTool, mapAntigravityTool } from "./tools";

export const ANTIGRAVITY_CAPABILITIES: Capabilities = {
  ...NO_CAPABILITIES,
  steer: true,
  resume: true,
  images: true,
  compact: true,
  plan: true,
  subagents: true,
  fork: true,
  multimodal: true,
};

/** External dependencies injected into `AntigravityProvider` for unit tests. */
export interface AntigravityDeps extends AcpProviderDeps {
  readonly prepareProfile?: (profile: AntigravityProfileConfig, env: Env) => Promise<void>;
}

class AntigravityState {
  profile: AntigravityProfileConfig | null = null;
  sandbox = false;
  tier: string | null = null;
  email: string | null = null;
  #prepared: Promise<void> | null = null;
  readonly #prepareFn: (profile: AntigravityProfileConfig, env: Env) => Promise<void>;

  constructor(prepareFn: (profile: AntigravityProfileConfig, env: Env) => Promise<void>) {
    this.#prepareFn = prepareFn;
  }

  setConfig(next: AntigravityProfileConfig | null, sandbox: boolean): boolean {
    const profileChanged = !sameProfile(this.profile, next);
    const sandboxChanged = this.sandbox !== sandbox;
    if (!profileChanged && !sandboxChanged) {
      return false;
    }
    this.sandbox = sandbox;
    if (profileChanged) {
      this.profile = next;
      this.#prepared = null;
      this.tier = null;
      this.email = null;
    }
    return true;
  }

  async prepare(env: Env): Promise<void> {
    const { profile } = this;
    if (profile === null) {
      return;
    }
    this.#prepared ??= this.#prepareFn(profile, env).catch((error: unknown) => {
      this.#prepared = null;
      throw error;
    });
    await this.#prepared;
  }
}

/** Google Antigravity provider driving unmodified `agy acp` over ACP v1 stdio JSON-RPC. */
export class AntigravityProvider extends AcpProvider {
  constructor(deps: AntigravityDeps) {
    const state = new AntigravityState(deps.prepareProfile ?? prepareAntigravityProfile);
    super({
      id: "antigravity",
      name: ANTIGRAVITY_NAME,
      capabilities: ANTIGRAVITY_CAPABILITIES,
      briefs: true,
      installCommand: ANTIGRAVITY_INSTALL,
      signInCommand: ANTIGRAVITY_SIGN_IN,
      missing: {
        person: "Google Antigravity isn't installed.",
        copy: "Koyo doesn't put Google Antigravity on hosts: its installer can't install the "
          + "version on the Mac this host was added from, only the latest.",
      },
      missingLaunchMessage: {
        person: "Google Antigravity isn't installed. Install `agy`, then try again.",
        copy: "Google Antigravity isn't installed here. Koyo doesn't put it on hosts: its "
          + "installer can't install the version on the Mac this host was added from, only the "
          + "latest.",
      },
      suspendedUrl: ANTIGRAVITY_APPEAL_URL,
      args: (spec) => antigravityArgs(state.profile, state.sandbox, spec),
      authMethodId: () => antigravityAuthMethodId(state.profile?.authMethod),
      onConfig: (config) => state.setConfig(config.antigravityProfile, config.antigravitySandbox),
      cacheScope: () => `${profileScope(state.profile)}:${state.sandbox ? "sandbox" : "plain"}`,
      prepare: async (env) => {
        await state.prepare(env);
      },
      onMeta: (meta) => {
        const info = extractAntigravityMeta(meta);
        if (info.tier !== undefined) {
          state.tier = info.tier;
        }
        if (info.email !== undefined) {
          state.email = info.email;
        }
      },
      account: () => (state.email === null && state.tier === null
        ? null
        : { email: state.email, plan: state.tier }),
      readyMessage: antigravityVersionWarning,
      sessionHooks: {
        supportsSteering: antigravitySupportsSteering,
        sessionMeta: antigravitySessionMeta,
        extractLimits: antigravityExtractLimits,
        isInteraction: isAntigravityInteraction,
        koyoTool: antigravityKoyoTool,
        parseElicitation: parseAntigravityElicitation,
        optionWarning: antigravityOptionWarning,
        mapTool: mapAntigravityTool,
        mapCatalog: antigravityCatalog,
        createObserver: (sink) => new AntigravityObserver(sink, () => state.profile),
      },
      instructions: (config) => antigravitySystemPrompt(config.koyoTools !== null),
      cli: {
        refusal: antigravityRefusal,
        resume: antigravityResume,
        ask: antigravityAsk,
        adds: antigravityAdds,
        own: antigravityOwn,
        prepare: prepareAntigravity,
        report: antigravityReport,
        isSetUp: antigravityIsSetUp,
        setUp: setUpAntigravity,
        instructions: antigravityCliInstructions,
      },
    }, deps);
  }
}

function profileScope(profile: AntigravityProfileConfig | null): string {
  return profile === null
    ? "system"
    : [
        profile.id,
        profile.dir,
        profile.authMethod ?? "",
        profile.gcpProject ?? "",
        profile.gcpLocation ?? "",
      ].join(":");
}

function sameProfile(
  left: AntigravityProfileConfig | null,
  right: AntigravityProfileConfig | null,
): boolean {
  if (left === right) {
    return true;
  }
  if (left === null || right === null) {
    return false;
  }
  return left.id === right.id
    && left.dir === right.dir
    && left.authMethod === right.authMethod
    && left.gcpProject === right.gcpProject
    && left.gcpLocation === right.gcpLocation;
}
