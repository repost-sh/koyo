import type {
  AccountInfo,
  ModelInfo,
  SDKControlInitializeResponse,
  SlashCommand,
} from "@anthropic-ai/claude-agent-sdk";

import type { Place } from "../../place/place";
import type { Command, Model } from "../../protocol/methods";
import { type ProviderReport, providerReport } from "../provider";
import type { Env } from "../shared/environment";
import type { Harness } from "../shared/harnesses";
import { type ByWhose, type Whose, whose } from "../shared/whose";
import { once } from "./once";
import { type Invocation, probeOptions } from "./options";
import type { Start } from "./session";

export const CLAUDE_NAME = "Claude Code";
export const CLAUDE_INSTALL = "curl -fsSL https://claude.ai/install.sh | bash";
export const CLAUDE_SIGN_IN = "claude auth login";

const CLAUDE_STATUS = {
  provider: "claude",
  name: CLAUDE_NAME,
  installCommand: CLAUDE_INSTALL,
  signInCommand: CLAUDE_SIGN_IN,
} as const;

/** How Claude Code comes to be installed, by whose copy runs (docs/hosts.md 5.2). */
const INSTALL: ByWhose<string> = {
  /** The person's own, which they install. */
  person: "Install Claude Code.",
  /** Koyo's copy, on a host: Koyo puts it there, at the version its main machine has. */
  copy: "Koyo puts Claude Code here itself, at the version on the Mac this host was added from.",
};

/**
 * How Claude Code comes to be signed in where no account's token is given, as one given always
 * signs it in, by whose copy runs: the person's own with Claude's command, in a terminal where it
 * runs; Koyo's copy, on a host, has a folder of its own that nobody signs in to, and runs on the
 * pool's account in use alone.
 */
const SIGN_IN: ByWhose<string> = {
  person: "Sign in to Claude.",
  copy: "Add a Claude account in Settings → Accounts.",
};

/** How long a probe may take to be answered. */
const PROBE_MS = 25_000;

/** The CLI's initialize answer, for the folder it's started in, in that folder's `place`. */
export async function probe(
  start: Start,
  place: Place,
  invocation: Omit<Invocation, "spawn">,
): Promise<SDKControlInitializeResponse> {
  return await once(start, {
    label: "Claude's probe",
    ms: PROBE_MS,
    place,
    options: (spawn) => probeOptions({ ...invocation, spawn }),
  }, async (conversation) => await conversation.initializationResult());
}

/**
 * What a row goes by once it's chosen. "Default" says nothing of what runs, so that row goes by
 * the name of the row that runs the same model, or else the id of what it runs.
 */
function label(model: ModelInfo, list: readonly ModelInfo[]): string {
  if (model.value !== "default" || model.resolvedModel === undefined) {
    return model.displayName;
  }
  const same = list.find((other) => other !== model && other.resolvedModel === model.resolvedModel);
  return same?.displayName ?? model.resolvedModel;
}

export function models(list: readonly ModelInfo[]): Model[] {
  return list.map((model) => ({
    id: model.value,
    name: model.displayName,
    label: label(model, list),
    runs: model.resolvedModel ?? null,
    efforts: model.supportedEffortLevels ?? [],
    fast: model.supportsFastMode ?? false,
    auto: model.supportsAutoMode ?? false,
  }));
}

/** The listed model of the id `named`, or else one that runs it, the Default row last. */
function row(named: string, listed: readonly Model[]): Model | undefined {
  const runsIt = listed.filter((model) => model.runs === named);
  return listed.find((model) => model.id === named)
    ?? runsIt.find((model) => model.id !== "default")
    ?? runsIt[0];
}

/**
 * The id of the model `named` runs, which a chat that names none runs on: the listed model of
 * that id, or else one that runs it, the Default row last as it says least; or else `named`
 * itself. Null when nothing is named, and the first row, Claude's recommendation, runs.
 */
export function defaultModel(named: string | undefined, listed: readonly Model[]): string | null {
  return named === undefined || named === "" ? null : row(named, listed)?.id ?? named;
}

/**
 * What the model a reply names by its id, `wire`, goes by: the name of the listed model of that
 * id, or that runs it; null where none does but the Default row, which says nothing of its own.
 */
export function modelName(wire: string, listed: readonly Model[]): string | null {
  const named = listed.filter((model) => model.id !== "default");
  return row(wire, named)?.name ?? null;
}

export function commands(list: readonly SlashCommand[]): Command[] {
  return list.map((command) => ({
    name: command.name,
    description: command.description,
    argumentHint: command.argumentHint === "" ? null : command.argumentHint,
  }));
}

function authMethod(account: AccountInfo, env: Env): string | null {
  if (env["ANTHROPIC_API_KEY"] !== undefined) {
    return "api_key";
  }
  if (env["ANTHROPIC_BASE_URL"] !== undefined) {
    return "gateway";
  }
  if (account.tokenSource !== undefined && account.tokenSource !== "none") {
    return account.tokenSource;
  }
  if (account.apiKeySource !== undefined && account.apiKeySource !== "none") {
    return account.apiKeySource;
  }
  return null;
}

/**
 * The status of a CLI that answered its probe, `runs`' copy, started as `given`, the email of the
 * account whose token it was given, if any: its account goes by that email, which Claude may not
 * know of a token.
 */
export function readyStatus(
  found: Harness,
  init: SDKControlInitializeResponse,
  given: string | null,
  runs: Whose,
): ProviderReport {
  const { account } = init;
  const method = authMethod(account, found.env);
  const signed = method !== null || account.tokenSource !== "none" || account.email !== undefined;
  return providerReport({
    ...CLAUDE_STATUS,
    state: signed ? "ready" : "signed_out",
    executable: found.executable,
    version: found.version ?? init.claude_code_version ?? null,
    account: signed
      ? { email: given ?? account.email ?? null, plan: account.subscriptionType ?? null }
      : null,
    message: signed ? null : SIGN_IN[runs],
    authMethod: method,
  });
}

/**
 * The status when the CLI was found but probing it failed: with no command to sign in, as the
 * window shows none for an error.
 */
export function errorStatus(found: Harness, message: string): ProviderReport {
  return providerReport({
    ...CLAUDE_STATUS,
    signInCommand: null,
    state: "error",
    executable: found.executable,
    version: found.version,
    message,
  });
}

/** The status when no CLI was found, on a host if `onHost`. */
export function missingStatus(onHost: boolean): ProviderReport {
  return providerReport({
    ...CLAUDE_STATUS,
    state: "missing",
    message: INSTALL[whose(onHost)],
  });
}
