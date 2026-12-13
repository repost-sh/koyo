import type {
  CanUseTool,
  Options,
  PermissionMode,
  SpawnedProcess,
  SpawnOptions,
} from "@anthropic-ai/claude-agent-sdk";

import type { KoyoServer } from "../../place/place";
import { PROGRESS_PROMPT, PROGRESS_SERVER, PROGRESS_TOOL } from "../../progress/prompt";
import type { Mode } from "../../protocol/model";
import { brief } from "../../setup/brief";
import type { SessionSpec } from "../provider";
import type { Env } from "../shared/environment";
import { KOYO_READS, KOYO_WITHHELD, koyoSystemPrompt } from "../shared/prompts";
import { MOD_TOOL, type ProgressTools } from "./progress";

/** Claude's permission mode for each of Koyo's modes, which are named for people (C12). */
export const PERMISSION: Readonly<Record<Mode, PermissionMode>> = {
  ask: "default",
  accept_edits: "acceptEdits",
  auto: "auto",
  full_access: "bypassPermissions",
};

/** The Koyo mode `mode` is; `null` for plan mode and the modes Koyo doesn't offer. */
export function modeOf(mode: PermissionMode): Mode | null {
  switch (mode) {
    case "default": {
      return "ask";
    }
    case "acceptEdits": {
      return "accept_edits";
    }
    case "auto": {
      return "auto";
    }
    case "bypassPermissions": {
      return "full_access";
    }
    case "plan":
    case "dontAsk": {
      return null;
    }
  }
}

/** The mode to ask for, the plan toggle first; `undefined` leaves it to Claude's settings. */
function requested(plan: boolean, mode: Mode | null): PermissionMode | undefined {
  if (plan) {
    return "plan";
  }
  return mode === null ? undefined : PERMISSION[mode];
}

/**
 * Whether a session opened in `mode`, planning or not, approves tools through the person: in
 * every mode but Full access, and in plan mode always (T3 adapter pitfalls 14, 15).
 */
export function asks(plan: boolean, mode: Mode | null): boolean {
  return plan || mode !== "full_access";
}

/**
 * How a query's CLI is started: the program, the environment and the folder it runs in, and
 * what spawns it in the chat's place.
 */
export interface Invocation {
  readonly executable: string;
  readonly env: Env;
  readonly cwd: string;
  readonly spawn: (options: SpawnOptions) => SpawnedProcess;
}

/** What keeps a CLI that's only asked something from starting anything else. */
const ALONE = {
  settings: { disableAllHooks: true },
  mcpServers: {},
  strictMcpConfig: true,
} satisfies Options;

/** Where every query runs, and how its CLI is started. */
function invoked(invocation: Invocation): Pick<
  Options,
  "pathToClaudeCodeExecutable" | "cwd" | "env" | "spawnClaudeCodeProcess"
> {
  return {
    pathToClaudeCodeExecutable: invocation.executable,
    cwd: invocation.cwd,
    env: invocation.env,
    spawnClaudeCodeProcess: invocation.spawn,
  };
}

/** MCP servers a session is given, with the tools allowed without asking and those taken away. */
type Tools = Required<Pick<Options, "mcpServers" | "allowedTools" | "disallowedTools">>;

/**
 * What a chat with Koyo's tools may do with them: their reads are allowed, and what a chat
 * shouldn't reach for is taken away: Claude's own worktrees, which move the session's folder
 * where the chat can't follow, deleting a worktree, which an agent isn't granted, and launching
 * Koyo, which a chat would do only once the person quit it.
 */
export function koyoToolRules(): Pick<Tools, "allowedTools" | "disallowedTools"> {
  return {
    allowedTools: KOYO_READS.map((name) => `mcp__koyo__${name}`),
    disallowedTools: [
      "EnterWorktree",
      "ExitWorktree",
      ...KOYO_WITHHELD.map((name) => `mcp__koyo__${name}`),
    ],
  };
}

/**
 * Koyo's tools for a chat: Koyo's MCP server as the chat's place starts it, `server`, from the
 * host's own `koyo`, started with `env`, which says what the server can't find out itself (the
 * chat it serves in Koyo's chat view, the data folder of the Koyo a CLI chat runs in); the app
 * trusts it as it trusts an agent in its terminals. What the chat may do with them is
 * `koyoToolRules`'.
 */
export function koyoTools(server: KoyoServer, env: Readonly<Record<string, string>>): Tools {
  return {
    mcpServers: {
      koyo: { type: "stdio", command: server.command, args: [...server.args], env: { ...env } },
    },
    ...koyoToolRules(),
  };
}

/**
 * The progress tool (docs/chat.md 5.5): its server, its one tool allowed without asking, and
 * the person's own mod's plan tool taken away, so a chat has one plan tool, and with its tool the
 * mod's prompt goes too.
 */
function planTools(progress: ProgressTools): Tools {
  return {
    mcpServers: { [PROGRESS_SERVER]: progress.server },
    allowedTools: [PROGRESS_TOOL],
    disallowedTools: [MOD_TOOL],
  };
}

/** Each of `tools` together; nothing at all of none. */
function joined(tools: readonly Tools[]): Partial<Tools> {
  if (tools.length === 0) {
    return {};
  }
  return {
    mcpServers: Object.fromEntries(tools.flatMap((each) => Object.entries(each.mcpServers))),
    allowedTools: tools.flatMap((each) => each.allowedTools),
    disallowedTools: tools.flatMap((each) => each.disallowedTools),
  };
}

/** What a chat's session is opened with beside its spec. */
interface Opening {
  /** Whether the conversation has turns to continue. */
  readonly resume: boolean;
  /** How tools are approved, when the session asks the person (`asks`). */
  readonly canUseTool: CanUseTool;
  /** What keeps the chat's plan, while the spec asks for it; made for each process. */
  readonly progress: ProgressTools | null;
}

function sessionArg(
  spec: SessionSpec,
  resume: boolean,
): Pick<Options, "resume" | "sessionId" | "resumeSessionAt"> {
  if (spec.sessionId === null) {
    return {};
  }
  if (!resume) {
    return { sessionId: spec.sessionId };
  }
  return {
    resume: spec.sessionId,
    ...(spec.resumeAt === null ? {} : { resumeSessionAt: spec.resumeAt }),
  };
}

/**
 * What Koyo adds to Claude Code's own system prompt in a chat session: what it's told of Koyo,
 * of Koyo's tools while the chat has them (`tools`), and of the plan while it keeps one.
 */
export function sessionInstructions(tools: boolean, plan: boolean): string {
  return koyoSystemPrompt(tools, plan ? PROGRESS_PROMPT : null);
}

/**
 * What a session of the chat `spec` opens adds to Claude Code's own system prompt: Koyo's
 * instructions while they're on, with the plan's while it keeps one (`plan`), then the chat's
 * brief whatever Koyo's settings say, so compacting the conversation never loses it; `null`
 * when there's neither.
 */
export function appended(
  spec: Pick<SessionSpec, "instructions" | "koyoTools" | "brief">,
  plan: boolean,
): string | null {
  const parts = [
    ...(spec.instructions ? [sessionInstructions(spec.koyoTools !== null, plan)] : []),
    ...(spec.brief === null ? [] : [brief(spec.brief)]),
  ];
  return parts.length === 0 ? null : parts.join("\n\n");
}

/**
 * What makes a chat's CLI install the plugins Claude's settings enable before its first turn:
 * started headless, it otherwise skips one that isn't installed yet. Only a plugin not yet
 * installed makes the start wait, for as long as adding its marketplace and installing it take.
 */
const PLUGINS: Env = { CLAUDE_CODE_SYNC_PLUGIN_INSTALL: "1" };

/**
 * A chat session's options: Claude Code's own system prompt (an omitted one is empty) with,
 * while Koyo's instructions are on, what it's told of Koyo (`KOYO_PROMPT`), of Koyo's tools
 * while it has them, and of the plan while it keeps one, then the chat's brief whatever Koyo's
 * settings say (`appended`); with the progress tool's hooks, text as it streams, a subagent's
 * words as well as its tools, what the model thought (left out unless asked for, and asked for
 * by the flag: the `thinking` option would also turn thinking on for someone who has it off),
 * and a permission mode only when the chat or Koyo names one, so Claude's own settings choose
 * otherwise (C12), and the enabled plugins installed first.
 */
export function sessionOptions(
  spec: SessionSpec,
  invocation: Invocation,
  opening: Opening,
): Options {
  const mode = spec.permission;
  const permissionMode = requested(spec.plan, mode);
  const server = spec.koyoTools;
  const { progress } = opening;
  const append = appended(spec, progress !== null);
  const tools = [
    ...(server === null ? [] : [koyoTools(server, { KOYO_CHAT: spec.threadId })]),
    ...(progress === null ? [] : [planTools(progress)]),
  ];
  return {
    ...invoked(invocation),
    env: { ...invocation.env, ...PLUGINS },
    ...sessionArg(spec, opening.resume),
    systemPrompt: append === null
      ? { type: "preset", preset: "claude_code" }
      : { type: "preset", preset: "claude_code", append },
    ...joined(tools),
    ...(progress === null ? {} : { hooks: progress.hooks }),
    includePartialMessages: true,
    forwardSubagentText: true,
    extraArgs: { "thinking-display": "summarized" },
    ...(asks(spec.plan, mode) ? { canUseTool: opening.canUseTool } : {}),
    ...(spec.model === null ? {} : { model: spec.model }),
    ...(spec.effort === null ? {} : { effort: spec.effort }),
    ...(spec.fast ? { settings: { fastMode: true } } : {}),
    ...(permissionMode === undefined ? {} : { permissionMode }),
    ...(mode === "full_access" ? { allowDangerouslySkipPermissions: true } : {}),
    toolConfig: { askUserQuestion: { previewFormat: "markdown" } },
    enableFileCheckpointing: true,
  };
}

/**
 * The options of a session opened only to ask about a conversation's files: no hooks, no MCP
 * servers and nothing said, so the CLI makes no API call and the transcript doesn't grow.
 */
export function filesOptions(invocation: Invocation, sessionId: string): Options {
  return { ...invoked(invocation), ...ALONE, resume: sessionId, enableFileCheckpointing: true };
}

/**
 * The initialization-only probe's options: no transcript, no hooks, no MCP servers, so the
 * CLI only starts, answers its initialize request and is closed, with no API call.
 */
export function probeOptions(invocation: Invocation): Options {
  return {
    ...invoked(invocation),
    ...ALONE,
    persistSession: false,
  };
}

/** The title query's options: the smallest model, one turn, no tools, settings or transcript. */
export function titleOptions(invocation: Invocation): Options {
  return {
    ...invoked(invocation),
    model: "haiku",
    tools: [],
    settingSources: [],
    persistSession: false,
    maxTurns: 1,
  };
}
