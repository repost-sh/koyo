import { join } from "node:path";

import { z } from "zod";

import { errorMessage, log } from "../../log";
import { koyoServerHere } from "../../place/here";
import type { Beside, Mode } from "../../protocol/model";
import { opening } from "../../threads/records";
import type { CliBin } from "../acp/provider";
import {
  CHAT_ENV,
  type CliChat,
  cliMode,
  type CliReport,
  HOOK_SECONDS,
  type Koyo,
  NOTHING_REPORTED,
  ownArgs,
  reporter,
  shellQuoted,
} from "../cli";
import type { Config } from "../provider";
import { keepFile, readText, settingsJson } from "../shared/files";
import { KOYO_WITHHELD, koyoCliInstructions, koyoToolRunsUnasked } from "../shared/prompts";

const GROK = "grok";
const PLUGIN = "koyo";

const HOOKS = [
  "SessionStart",
  "UserPromptSubmit",
  "PreToolUse",
  "PostToolUse",
  "PostToolUseFailure",
  "PermissionRequest",
  "Notification",
  "SubagentStart",
  "SubagentStop",
  "Stop",
  "StopFailure",
  "SessionEnd",
] as const;

const Plugins = z.array(z.object({
  name: z.string(),
  enabled: z.boolean().optional(),
  path: z.string().optional(),
  installPath: z.string().optional(),
}).loose());

type Plugin = z.infer<typeof Plugins>[number];

const HookPayload = z.object({
  sessionId: z.string().min(1).optional(),
  session_id: z.string().min(1).optional(),
  source: z.string().optional(),
  reason: z.string().optional(),
  toolName: z.string().optional(),
  tool_name: z.string().optional(),
  notificationType: z.string().optional(),
  notification_type: z.string().optional(),
  lastAssistantMessage: z.string().optional(),
  last_assistant_message: z.string().optional(),
  backgroundTasks: z.array(z.object({
    type: z.string().optional(),
    kind: z.string().optional(),
    status: z.string().optional(),
  }).loose()).optional(),
}).loose();
type HookPayload = z.infer<typeof HookPayload>;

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
  const rules = config.instructions ? koyoCliInstructions(config) : null;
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

/** Keeps Koyo's Grok plugin updated when installed in the `grok` at `bin`. */
export async function prepareGrok(chat: CliChat, bin: CliBin): Promise<void> {
  const has = await installed(bin);
  const folder = has?.path ?? has?.installPath;
  if (has !== null && (folder === undefined || await differs(folder, chat.koyo))) {
    await installPlugin(chat.koyo, chat.files, bin);
  }
}

/** Whether Koyo's plugin is installed and enabled in the `grok` at `bin`. */
export async function grokIsSetUp(bin: CliBin): Promise<boolean> {
  const found = await installed(bin);
  return found !== null && found.enabled !== false;
}

/** Installs and enables Koyo's plugin in `grok`, or uninstalls it when turned off. */
export async function setUpGrok(
  on: boolean,
  koyo: Koyo,
  files: string,
  bin: CliBin,
): Promise<void> {
  if (on) {
    await installPlugin(koyo, files, bin);
    await bin.run(["plugin", "enable", PLUGIN]);
  } else if (await plugin(bin) !== null) {
    await bin.run(["plugin", "uninstall", PLUGIN]);
  }
}

/** What Koyo adds to the instructions of a CLI chat in `grok`. */
export function grokCliInstructions(config: Config): string | null {
  return config.instructions ? koyoCliInstructions(config) : null;
}

/** Translates Grok's lifecycle hooks into Koyo CLI chat state and Koyo MCP tool decisions. */
export function grokReport(
  event: string,
  payload: unknown,
  _config: Config,
  mode: Mode | null,
): CliReport {
  const parsed = HookPayload.safeParse(payload);
  const given = parsed.success ? parsed.data : {};
  return event === "PreToolUse"
    ? preToolUse(given, mode)
    : { ...turnReport(event, given), beside: besideOf(given) };
}

function preToolUse(given: HookPayload, mode: Mode | null): CliReport {
  const rawName = given.toolName ?? given.tool_name;
  const tool = rawName === undefined ? null : koyoToolFromName(rawName);
  if (tool !== null && KOYO_WITHHELD.includes(tool)) {
    return {
      output: JSON.stringify({
        decision: "deny",
        reason: "A chat isn't given this tool of Koyo's.",
      }),
    };
  }
  if (tool !== null && koyoToolRunsUnasked(tool, mode)) {
    return { output: JSON.stringify({ decision: "allow" }) };
  }
  return { state: "working", output: "" };
}

function koyoToolFromName(name: string): string | null {
  if (name.startsWith("mcp__koyo__")) {
    return name.slice("mcp__koyo__".length);
  }
  if (name.startsWith("koyo__")) {
    return name.slice("koyo__".length);
  }
  return name.startsWith("koyo:") ? name.slice("koyo:".length) : null;
}

function turnReport(event: string, given: HookPayload): CliReport {
  const conversation = given.sessionId ?? given.session_id;
  switch (event) {
    case "SessionStart": {
      return {
        conversation,
        state: given.source === "compact" ? undefined : "idle",
        output: "",
      };
    }
    case "UserPromptSubmit":
    case "PostToolUse":
    case "PostToolUseFailure":
    case "SubagentStart":
    case "SubagentStop": {
      return { conversation, state: "working", output: "" };
    }
    case "PermissionRequest": {
      return { conversation, state: "needs_you", output: "" };
    }
    case "Notification": {
      return notified(given.notificationType ?? given.notification_type ?? "");
    }
    case "Stop": {
      const said = opening(given.lastAssistantMessage ?? given.last_assistant_message ?? "")
        ?? undefined;
      return { conversation, state: "idle", said, output: "" };
    }
    case "StopFailure": {
      return { conversation, state: "idle", output: "" };
    }
    case "SessionEnd": {
      return given.reason === "clear" || given.reason === "resume"
        ? NOTHING_REPORTED
        : { conversation, state: "ended", output: "" };
    }
    default: {
      return NOTHING_REPORTED;
    }
  }
}

function notified(kind: string): CliReport {
  switch (kind) {
    case "permission_prompt":
    case "elicitation_dialog": {
      return { state: "needs_you", output: "" };
    }
    case "idle_prompt": {
      return { state: "idle", output: "" };
    }
    default: {
      return NOTHING_REPORTED;
    }
  }
}

function besideOf(given: HookPayload): Beside | undefined {
  if (given.backgroundTasks === undefined) {
    return undefined;
  }
  const running = given.backgroundTasks.filter((task) => task.status === "running");
  const subagents = running.filter((task) => (task.type ?? task.kind) === "subagent").length;
  return { subagents, tasks: running.length - subagents };
}

function chatHook(koyo: Koyo, event: string): object {
  const report = `exec ${reporter(koyo, GROK, event)}`;
  const script = `if [ -n "\${${CHAT_ENV}-}" ]; then ${report}; else cat >/dev/null; fi`;
  return { type: "command", command: `/bin/sh -c ${shellQuoted(script)}`, timeout: HOOK_SECONDS };
}

function pluginFiles(koyo: Koyo): Record<string, string> {
  const manifest = {
    name: PLUGIN,
    version: "1.0.0",
    description: "Koyo's tools and lifecycle hooks, for the chats Koyo runs in grok.",
  };
  const entry = koyoServerHere(koyo.program);
  const server = {
    command: entry.command,
    args: [...entry.args, "--chat"],
    env: { KOYO_DATA_DIR: koyo.dataDir },
  };
  const hooks = Object.fromEntries(HOOKS.map((hook) => [hook, [{
    ...(hook === "PreToolUse" || hook === "PostToolUse" || hook === "PostToolUseFailure"
      ? { matcher: ".*" }
      : {}),
    hooks: [chatHook(koyo, hook)],
  }]]));
  return {
    ".grok-plugin/plugin.json": settingsJson(manifest),
    ".mcp.json": settingsJson({ mcpServers: { [PLUGIN]: server } }),
    "hooks/hooks.json": settingsJson({ hooks }),
  };
}

async function plugin(bin: CliBin): Promise<Plugin | null> {
  const listed: unknown = JSON.parse(await bin.run(["plugin", "list", "--json"]));
  return Plugins.parse(listed).find((one) => one.name === PLUGIN) ?? null;
}

async function installed(bin: CliBin): Promise<Plugin | null> {
  try {
    return await plugin(bin);
  } catch (error) {
    log.warn("grok's plugins couldn't be listed", errorMessage(error));
    return null;
  }
}

async function differs(folder: string, koyo: Koyo): Promise<boolean> {
  const same = await Promise.all(
    Object.entries(pluginFiles(koyo))
      .map(async ([name, text]) => await readText(join(folder, name)) === text),
  );
  return same.includes(false);
}

async function installPlugin(koyo: Koyo, files: string, bin: CliBin): Promise<void> {
  const folder = join(files, "plugin");
  await Promise.all(
    Object.entries(pluginFiles(koyo)).map(async ([name, text]) => {
      await keepFile(join(folder, name), text);
    }),
  );
  await bin.run(["plugin", "install", "--trust", folder]);
}
