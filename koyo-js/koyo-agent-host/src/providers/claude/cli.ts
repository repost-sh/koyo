import { join } from "node:path";

import { z } from "zod";

import type { KoyoServer, Place } from "../../place/place";
import type { Beside } from "../../protocol/model";
import { opening } from "../../threads/records";
import {
  cliMode,
  type CliReport,
  HOOK_SECONDS,
  type Koyo,
  NOTHING_REPORTED,
  ownArgs,
  reporter,
} from "../cli";
import type { Config } from "../provider";
import { settingsJson } from "../shared/files";
import { KOYO_TOOLS_PROMPT } from "../shared/prompts";
import { koyoToolRules, koyoTools, PERMISSION } from "./options";

/**
 * The hooks of Claude Code that say what a chat is doing, each of which the reporter's plugin
 * runs `koyo cli-chat report claude <hook>` for. A CLI that doesn't know one of them loads the
 * plugin all the same, and runs the ones it knows (measured on 2.1.333).
 */
const HOOKS = [
  "SessionStart",
  "UserPromptSubmit",
  "PostToolUse",
  "PostToolUseFailure",
  "PermissionRequest",
  "PermissionDenied",
  "Notification",
  "Elicitation",
  "ElicitationResult",
  "SubagentStop",
  "Stop",
  "StopFailure",
  "SessionEnd",
] as const;

/** The files a chat's Claude Code is started with, in Claude's folder among the host's. */
export interface ClaudeFiles {
  /** The `koyo` MCP server, as `--mcp-config` reads one. */
  readonly mcp: string;
  /** What Koyo adds to Claude Code's own instructions. */
  readonly instructions: string;
  /** The plugin whose hooks report the chat to the host. */
  readonly plugin: string;
}

export function claudeFiles(folder: string): ClaudeFiles {
  return {
    mcp: join(folder, "mcp.json"),
    instructions: join(folder, "instructions.md"),
    plugin: join(folder, "plugin"),
  };
}

/**
 * The arguments a chat's Claude Code starts with, in `conversation` if it's in one. Koyo's
 * come first and the person's last, so theirs win where the CLI takes one value. What the
 * person asked as they opened the chat, `ask`, comes after them all as its first message,
 * past a `--` so that no option before it takes it and none is read in it.
 */
export function claudeArgs(
  conversation: string | null,
  config: Config,
  files: ClaudeFiles,
  ask: string | null,
): string[] {
  return [
    ...(conversation === null ? [] : ["--resume", conversation]),
    ...claudeAdds(config, files),
    ...claudeOwn(config),
    ...(ask === null ? [] : ["--", ask]),
  ];
}

/**
 * Koyo's own arguments for a chat's Claude Code: its tools, its instructions and the plugin
 * that reports. The options that take several values are written as one word each, so none
 * takes the word after it. The instructions go by file, which leaves `--append-system-prompt`
 * to the person: Claude Code appends both.
 */
export function claudeAdds(config: Config, files: ClaudeFiles): string[] {
  return [
    ...(config.koyoTools === null ? [] : toolArgs(config.instructions, files)),
    "--plugin-dir",
    files.plugin,
  ];
}

/** What the person's settings come to as Claude Code's arguments: the mode, then their own. */
export function claudeOwn(config: Config): string[] {
  const mode = cliMode(config, "claude");
  return [
    ...(mode === null ? [] : ["--permission-mode", PERMISSION[mode]]),
    ...ownArgs(config, "claude"),
  ];
}

/** Koyo's tools as Claude Code's arguments, with how to use them while `instructed`. */
function toolArgs(instructed: boolean, files: ClaudeFiles): string[] {
  const { allowedTools, disallowedTools } = koyoToolRules();
  return [
    `--mcp-config=${files.mcp}`,
    `--allowedTools=${allowedTools.join(",")}`,
    `--disallowedTools=${disallowedTools.join(",")}`,
    ...(instructed ? ["--append-system-prompt-file", files.instructions] : []),
  ];
}

/**
 * Writes the files `claudeArgs` names under Koyo's settings `config`, for a Claude Code that
 * `koyo` started in `place`, where it reads them: while Koyo's tools are on, the server entry
 * that starts Koyo's MCP server as the place starts it, on the data folder that Koyo serves, and
 * Koyo's instructions; and the reporter's plugin. Each start writes them, and they read the same
 * until Koyo moves.
 */
export async function writeClaudeFiles(
  files: ClaudeFiles,
  koyo: Koyo,
  place: Place,
  config: Config,
): Promise<void> {
  const manifest = {
    name: "koyo-chat",
    description: "Tells Koyo what this chat is doing, for the chat's row in Koyo's sidebar.",
  };
  const hooks = Object.fromEntries(HOOKS.map((hook) => [hook, [{
    hooks: [{
      type: "command",
      command: reporter(koyo, "claude", hook),
      timeout: HOOK_SECONDS,
    }],
  }]]));
  const tools = config.koyoTools;
  await Promise.all([
    ...(tools === null ? [] : toolFiles(files, place.koyoServer(tools), koyo, place)),
    place.write(join(files.plugin, ".claude-plugin", "plugin.json"), settingsJson(manifest)),
    place.write(join(files.plugin, "hooks", "hooks.json"), settingsJson({ hooks })),
  ]);
}

/**
 * The files Koyo's tools need in `place`, its MCP file, whose entry starts `server`, and its
 * instructions.
 */
function toolFiles(
  files: ClaudeFiles,
  server: KoyoServer,
  koyo: Koyo,
  place: Place,
): Promise<void>[] {
  const { mcpServers } = koyoTools(server, { KOYO_DATA_DIR: koyo.dataDir });
  return [
    place.write(files.mcp, settingsJson({ mcpServers })),
    place.write(files.instructions, `${KOYO_TOOLS_PROMPT}\n`),
  ];
}

/** What a hook is given, of what says something of the chat. */
const Given = z.object({
  session_id: z.string().min(1).optional(),
  source: z.string().optional(),
  reason: z.string().optional(),
  notification_type: z.string().optional(),
  last_assistant_message: z.string().optional(),
  /** What the session has going in the background: its agents, shells and the like. */
  background_tasks: z.array(z.object({
    type: z.string(),
    status: z.string(),
    ambient: z.boolean().optional(),
  })).optional(),
});
type Given = z.infer<typeof Given>;

/** A hook's type of a background task that is an agent at work (measured on 2.1.334). */
const AGENT_TASK = "subagent";

/**
 * What the session runs beside its turn, as a hook that lists what's in the background says:
 * the agents among what runs there, and the rest, its shells and the like, without what isn't
 * activity, as a hosted chat's count leaves it out (`background.ts`). Nothing from a hook
 * that has no list.
 */
function besideOf(given: Given): Beside | undefined {
  const running = given.background_tasks
    ?.filter((task) => task.status === "running" && task.ambient !== true);
  if (running === undefined) {
    return undefined;
  }
  const subagents = running.filter((task) => task.type === AGENT_TASK).length;
  return { subagents, tasks: running.length - subagents };
}

/**
 * What Claude Code's hook `hook`, given `payload`, says of the chat. A conversation starts,
 * and starts again under a running CLI as the person clears or resumes one, which ends the
 * one before it without ending the chat. A turn is at work from the prompt to `Stop`, but
 * while the CLI waits on the person. Whichever hook lists what runs in the background says
 * what runs beside the turn, as `Stop` and a subagent's do: Claude Code takes a turn of its
 * own when one ends, whose `Stop` says what's left. The reporter prints nothing: Claude Code
 * reads what a hook prints.
 */
export function claudeReport(hook: string, payload: unknown): CliReport {
  const parsed = Given.safeParse(payload);
  const given = parsed.success ? parsed.data : {};
  return { ...turn(hook, given), beside: besideOf(given) };
}

/** What `hook`, given `given`, says of the chat's turn and conversation. */
function turn(hook: string, given: Given): CliReport {
  switch (hook) {
    case "SessionStart": {
      return {
        conversation: given.session_id,
        state: given.source === "compact" ? undefined : "idle",
        output: "",
      };
    }
    case "UserPromptSubmit":
    case "PostToolUse":
    case "PostToolUseFailure":
    case "PermissionDenied":
    case "ElicitationResult": {
      return { state: "working", output: "" };
    }
    case "PermissionRequest":
    case "Elicitation": {
      return { state: "needs_you", output: "" };
    }
    case "Notification": {
      return notified(given.notification_type ?? "");
    }
    case "Stop": {
      const said = opening(given.last_assistant_message ?? "") ?? undefined;
      return { state: "idle", said, output: "" };
    }
    case "StopFailure": {
      return { state: "idle", output: "" };
    }
    case "SessionEnd": {
      return given.reason === "clear" || given.reason === "resume"
        ? NOTHING_REPORTED
        : { state: "ended", output: "" };
    }
    default: {
      return NOTHING_REPORTED;
    }
  }
}

/** What a notification of kind `kind` says: the CLI waits on the person, or for a prompt. */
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
