import type { Mode } from "../../protocol/model";
import {
  cliMode,
  type CliReport,
  NOTHING_REPORTED,
  ownArgs,
} from "../cli";
import type { Config } from "../provider";
import { koyoCliInstructions, koyoSystemPrompt } from "../shared/prompts";

const GROK = "grok";

export function grokRefusal(_config: Config): string | null {
  return null;
}

export function grokAsk(text: string): string[] {
  return [text];
}

export function grokResume(conversation: string): string[] {
  return ["--resume", conversation];
}

export function grokAdds(_files: string): string[] {
  return [];
}

export function grokOwn(config: Config): string[] {
  const rules = grokCliInstructions(config);
  return [
    ...modeArgs(cliMode(config, GROK)),
    ...(rules === null ? [] : ["--rules", rules]),
    ...ownArgs(config, GROK),
  ];
}

function modeArgs(mode: Mode | null): string[] {
  switch (mode) {
    case null:
    case "ask": {
      return ["--permission-mode", "default"];
    }
    case "accept_edits": {
      return ["--permission-mode", "acceptEdits"];
    }
    case "auto": {
      return ["--permission-mode", "auto"];
    }
    case "full_access": {
      return ["--permission-mode", "bypassPermissions"];
    }
  }
}

export async function prepareGrok(): Promise<void> {
  await Promise.resolve();
}

export async function grokIsSetUp(): Promise<boolean> {
  await Promise.resolve();
  return true;
}

export async function setUpGrok(): Promise<void> {
  await Promise.resolve();
}

export function grokCliInstructions(config: Config): string | null {
  if (!config.instructions) {
    return null;
  }
  const tools = koyoCliInstructions(config);
  return tools === null ? koyoSystemPrompt(false) : koyoSystemPrompt(true);
}

export function grokReport(
  _event: string,
  _payload: unknown,
  _config: Config,
  _mode: Mode | null,
): CliReport {
  return NOTHING_REPORTED;
}
