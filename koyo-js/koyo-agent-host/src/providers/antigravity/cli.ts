import { join } from "node:path";

import { z } from "zod";

import { errorMessage, log } from "../../log";
import { koyoServerHere } from "../../place/here";
import type { Mode } from "../../protocol/model";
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
import { type Env, homeOf } from "../shared/environment";
import { keepFile, readText, settingsJson } from "../shared/files";
import { KOYO_TOOLS_PROMPT, KOYO_WITHHELD, koyoToolRunsUnasked } from "../shared/prompts";

/**
 * What `agy` reports by: its `title` command, run with the session's state as it changes.
 * Koyo's reporter is that command, and prints the conversation's title for `agy` to show.
 */
const TITLE = "title";
/**
 * The same, ahead of the person's own `title` command in a pipe: the reporter prints what
 * `agy` gave it, for theirs to read and print the title.
 */
const TITLE_PASSED = "title-passed";
/** The most of a title that's kept. */
const TITLE_LENGTH = 200;
/** What Koyo's plugin is called among `agy`'s, and its MCP server and its hooks in it. */
const PLUGIN = "koyo";
/** What `agy` calls the plugin's MCP server: the plugin's name, then the server's. */
const SERVER = `${PLUGIN}_${PLUGIN}`;
/**
 * Which of `agy`'s MCP servers is the chat's Koyo. The person may have set Koyo up in their own
 * `agy` too, as `koyo`, which reaches Koyo as a client from outside, and `agy` has no way to
 * leave it out of one session.
 */
const WHICH_SERVER = `This chat's koyo MCP server is the one listed as ${SERVER}. Call Koyo's `
  + "tools on it, never on one named plain koyo, which is the person's own.";
/** The hook `agy` runs as a conversation starts, which the plugin has report to the host. */
const SESSION_START = "SessionStart";
/** The hook `agy` runs before a tool, which the plugin has ask the host about Koyo's own. */
const PRE_TOOL_USE = "PreToolUse";
/**
 * The tools the plugin's hook hears of: every MCP tool, which `agy` calls through one tool of
 * its own, and those it calls by their own name, of which only Koyo's are heard.
 */
const MCP_CALL = "call_mcp_tool";
const KOYO_CALLS = `${MCP_CALL}|mcp_${SERVER}_.*`;

/** The settings of the one session, as `--settings` reads them, in Antigravity's `folder`. */
function sessionSettings(folder: string): string {
  return join(folder, "settings.json");
}

/**
 * Why Antigravity's own CLI can't run a chat under Koyo's settings, if it can't: an isolated
 * profile is a `--gemini-dir`, which only `agy acp` takes.
 */
export function antigravityRefusal(config: Config): string | null {
  return config.antigravityProfile === null
    ? null
    : "Antigravity's own CLI can't use the Antigravity profile Koyo is set to: only its chats "
      + "in Koyo's chat view can. Choose the system profile in Settings, or run the chat in "
      + "Koyo's chat view.";
}

/** The arguments that have a chat's `agy` start with `text` as the person's first message. */
export function antigravityAsk(text: string): string[] {
  return ["--prompt-interactive", text];
}

/** The argument that has a chat's `agy` go on in `conversation`. */
export function antigravityResume(conversation: string): string[] {
  return ["--conversation", conversation];
}

/**
 * Koyo's own arguments for a chat's `agy`: the session's settings. `agy` takes no MCP server
 * and no instructions for one session: those reach it by Koyo's plugin, once it's set up.
 */
export function antigravityAdds(folder: string): string[] {
  return ["--settings", sessionSettings(folder)];
}

/** What the person's settings come to as `agy`'s arguments: the mode, sandbox, then their own. */
export function antigravityOwn(config: Config): string[] {
  return [
    ...modeArgs(cliMode(config, "antigravity")),
    ...(config.antigravitySandbox ? ["--sandbox"] : []),
    ...ownArgs(config, "antigravity"),
  ];
}

/** `agy`'s own word for each of Koyo's modes; asking is what it does when told nothing. */
function modeArgs(mode: Mode | null): string[] {
  switch (mode) {
    case null:
    case "ask": {
      return [];
    }
    case "accept_edits": {
      return ["--mode", "accept-edits"];
    }
    case "auto": {
      return ["--mode", "auto"];
    }
    case "full_access": {
      return ["--dangerously-skip-permissions"];
    }
  }
}

/**
 * Writes the session settings `antigravityAdds` names, for the `agy` at `bin` that
 * `chat`'s Koyo starts. Its `title` command is Koyo's reporter, with the person's own `title`
 * command after it when their settings have one. The settings are the session's alone: the
 * person's settings file is read, never written. Koyo's plugin, if
 * `agy` has it, is brought up to this Koyo: another Koyo, or this one from elsewhere, may have
 * installed it.
 */
export async function prepareAntigravity(chat: CliChat, bin: CliBin): Promise<void> {
  await Promise.all([writeSessionSettings(chat, bin.env), keepPlugin(chat, bin)]);
}

async function writeSessionSettings(chat: CliChat, env: Env): Promise<void> {
  const own = await ownTitle(env);
  const command = own === null
    ? reporter(chat.koyo, "antigravity", TITLE)
    : `${reporter(chat.koyo, "antigravity", TITLE_PASSED)} | ${own}`;
  const settings = { title: { type: "command", command } };
  await keepFile(sessionSettings(chat.files), settingsJson(settings));
}

async function keepPlugin(chat: CliChat, bin: CliBin): Promise<void> {
  const has = await installed(bin);
  if (has !== null && await differs(has.path, chat.koyo)) {
    await installPlugin(chat.koyo, chat.files, bin);
  }
}

/**
 * The hook that reports `event` to the host from a chat's `agy`, and in any other session
 * takes what `agy` gives it and says nothing, without starting Koyo: the shell sees whose
 * session it is. A hook that says nothing leaves `agy` to do as it would without it.
 */
function chatHook(koyo: Koyo, event: string): object {
  const report = `exec ${reporter(koyo, "antigravity", event)}`;
  const script = `if [ -n "\${${CHAT_ENV}-}" ]; then ${report}; else cat >/dev/null; fi`;
  return { type: "command", command: `/bin/sh -c ${shellQuoted(script)}`, timeout: HOOK_SECONDS };
}

/**
 * Koyo's plugin for `agy`, as the files of its folder. `agy` takes no MCP server and no
 * instructions for one session, only from a plugin, which it loads in every session, so the
 * plugin does nothing in one that isn't a chat of Koyo's: its MCP server serves Koyo's tools
 * to a chat's `agy` alone (`koyo mcp --chat`), and its hooks tell the host of each
 * conversation that starts in a chat, which answers with what Koyo adds to its instructions,
 * and of each MCP tool about to run, which answers whether Koyo's own runs without asking. It is
 * one plugin for every session of the `agy` of this machine, where it's installed, so its server
 * starts as this machine starts it.
 */
function pluginFiles(koyo: Koyo): Record<string, string> {
  const manifest = {
    name: PLUGIN,
    displayName: "Koyo",
    version: "1.0.0",
    description: "Koyo's tools and instructions, for the chats Koyo runs in agy.",
  };
  const entry = koyoServerHere(koyo.program);
  const server = {
    command: entry.command,
    args: [...entry.args, "--chat"],
    env: { KOYO_DATA_DIR: koyo.dataDir },
  };
  const hooks = {
    enabled: true,
    [SESSION_START]: [chatHook(koyo, SESSION_START)],
    [PRE_TOOL_USE]: [{ matcher: KOYO_CALLS, hooks: [chatHook(koyo, PRE_TOOL_USE)] }],
  };
  return {
    "plugin.json": settingsJson(manifest),
    "mcp_config.json": settingsJson({ mcpServers: { [PLUGIN]: server } }),
    "hooks.json": settingsJson({ [PLUGIN]: hooks }),
  };
}

/** What `agy plugin list --json` says of each plugin, of what Koyo reads. */
const Plugins = z.array(z.object({ name: z.string(), enabled: z.boolean(), path: z.string() }));
type Plugin = z.infer<typeof Plugins>[number];

/** Koyo's plugin as the `agy` at `bin` lists it, if it has it. */
async function plugin(bin: CliBin): Promise<Plugin | null> {
  const listed: unknown = JSON.parse(await bin.run(["plugin", "list", "--json"]));
  return Plugins.parse(listed).find((one) => one.name === PLUGIN) ?? null;
}

/**
 * Koyo's plugin where a chat's status and its start read it: an `agy` whose plugins can't be
 * listed has none set up, and its chats start all the same.
 */
async function installed(bin: CliBin): Promise<Plugin | null> {
  try {
    return await plugin(bin);
  } catch (error) {
    log.warn("agy's plugins couldn't be listed", errorMessage(error));
    return null;
  }
}

/** Whether the plugin installed in `folder` isn't the one `koyo` has. */
async function differs(folder: string, koyo: Koyo): Promise<boolean> {
  const same = await Promise.all(
    Object.entries(pluginFiles(koyo))
      .map(async ([name, text]) => await readText(join(folder, name)) === text),
  );
  return same.includes(false);
}

/** Installs the plugin as `koyo` has it, written in the folder `files`, in place of any before. */
async function installPlugin(koyo: Koyo, files: string, bin: CliBin): Promise<void> {
  const folder = join(files, "plugin");
  await Promise.all(
    Object.entries(pluginFiles(koyo))
      .map(async ([name, text]) => {
        await keepFile(join(folder, name), text);
      }),
  );
  await bin.run(["plugin", "install", folder]);
}

/** Whether Koyo is set up in the `agy` at `bin`: it has Koyo's plugin, turned on. */
export async function antigravityIsSetUp(bin: CliBin): Promise<boolean> {
  return (await installed(bin))?.enabled === true;
}

/**
 * Sets Koyo up in the `agy` at `bin`, or takes it out: its plugin, installed and turned on
 * with `agy`'s own commands, or uninstalled if `agy` has it.
 */
export async function setUpAntigravity(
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

/**
 * What Koyo adds to the instructions of a conversation in a chat's `agy`, once it's set up:
 * which server Koyo's tools are on and how to use them, so nothing while the chat has none.
 * Koyo's Markdown view isn't the CLI's.
 */
export function antigravityCliInstructions(config: Config): string | null {
  return config.koyoTools === null ? null : `${WHICH_SERVER}\n\n${KOYO_TOOLS_PROMPT}`;
}

/** What `agy` gives its `title` command, of what says something of the chat. */
const Given = z.object({
  conversation_id: z.string().optional(),
  conversation_title: z.string().optional(),
  agent_state: z.string().optional(),
  tool_confirmation_pending: z.boolean().optional(),
  /** How many things the session runs in the background, while it has any. */
  task_count: z.number().optional(),
  subagent_count: z.number().optional(),
  cycle_mode: z.string().optional(),
});
type Given = z.infer<typeof Given>;

/** The person's own settings, of which Koyo's session settings take the `title` command's place. */
const OwnSettings = z.object({
  title: z.object({ command: z.string().min(1) }).optional(),
});

/** What `agy` gives the hook of a conversation that starts, of what Koyo reads. */
const Started = z.object({ conversationId: z.string().min(1).optional() });

/**
 * What a conversation that starts in a chat's `agy` says of the chat, and what the plugin's
 * hook prints for `agy`: Koyo's instructions as a system message of the conversation, while
 * they're on. `agy` runs the hook for a new conversation only, so one resumed keeps what it
 * was told, and it keeps a system message through a compaction (measured on 1.5.21).
 */
function started(payload: unknown, config: Config): CliReport {
  const words = config.instructions ? antigravityCliInstructions(config) : null;
  const step = { systemMessage: { systemMessage: words } };
  const answer = words === null ? {} : { injectSteps: [step] };
  return {
    conversation: Started.safeParse(payload).data?.conversationId,
    output: JSON.stringify(answer),
  };
}

/** What `agy` gives the hook of a tool about to run, of what Koyo reads. */
const Called = z.object({
  toolCall: z.object({
    name: z.string(),
    args: z.object({ ServerName: z.string(), ToolName: z.string() }).partial().optional(),
  }),
});

/** The tool of the chat's Koyo that `payload` says is about to run, if it's one of Koyo's. */
function koyoTool(payload: unknown): string | null {
  const called = Called.safeParse(payload).data?.toolCall;
  if (called === undefined) {
    return null;
  }
  const own = `mcp_${SERVER}_`;
  if (called.name.startsWith(own)) {
    return called.name.slice(own.length);
  }
  const through = called.name === MCP_CALL && called.args?.ServerName === SERVER;
  return through ? called.args?.ToolName ?? null : null;
}

/**
 * What the plugin's hook answers `agy` about a tool about to run in a chat whose `agy` is in
 * `mode`. One of Koyo's own runs without asking as it does in Koyo's chat view
 * (`koyoToolRunsUnasked`), the ones a chat is kept from are refused, and any other tool, or
 * one of Koyo's the mode asks about, is left to `agy`, which asks the person as it would.
 */
function toolAsked(payload: unknown, mode: Mode | null): CliReport {
  const tool = koyoTool(payload);
  if (tool !== null && KOYO_WITHHELD.includes(tool)) {
    const reason = "A chat isn't given this tool of Koyo's.";
    return { output: JSON.stringify({ decision: "deny", reason }) };
  }
  const unasked = tool !== null && koyoToolRunsUnasked(tool, mode);
  return { output: JSON.stringify({ decision: unasked ? "auto_approve" : "allow" }) };
}

/** Koyo's mode for `agy`'s own word for the one it's in; none for a word Koyo doesn't know. */
function modeOf(cycle: string | undefined): Mode | undefined {
  switch (cycle) {
    case "auto": {
      return "auto";
    }
    case "accept-edits": {
      return "accept_edits";
    }
    case "default":
    case "plan": {
      return "ask";
    }
    case undefined:
    default: {
      return undefined;
    }
  }
}

/**
 * What `agy` said of the chat by `event`, given `payload`, in a chat whose `agy` last said it's
 * in `mode`. Its `title` command says what the session is doing and the mode it's in, and the
 * reporter prints the conversation's title for `agy` to show, or `payload` as it came for the
 * person's own `title` command to read.
 */
export function antigravityReport(
  event: string,
  payload: unknown,
  config: Config,
  mode: Mode | null,
): CliReport {
  if (event === SESSION_START) {
    return started(payload, config);
  }
  if (event === PRE_TOOL_USE) {
    return toolAsked(payload, mode);
  }
  if (event !== TITLE && event !== TITLE_PASSED) {
    return NOTHING_REPORTED;
  }
  const parsed = Given.safeParse(payload);
  const given = parsed.success ? parsed.data : {};
  const title = filled(given.conversation_title)?.slice(0, TITLE_LENGTH);
  const state = stateOf(given);
  return {
    state,
    beside: state === undefined
      ? undefined
      : { subagents: given.subagent_count ?? 0, tasks: given.task_count ?? 0 },
    conversation: filled(given.conversation_id),
    title,
    mode: modeOf(given.cycle_mode),
    output: event === TITLE ? title ?? "" : JSON.stringify(payload),
  };
}

function filled(text: string | undefined): string | undefined {
  return text === undefined || text === "" ? undefined : text;
}

/** What the session is doing; nothing of a state that isn't a turn's, as while `agy` starts. */
function stateOf(given: Given): CliReport["state"] {
  if (given.tool_confirmation_pending === true) {
    return "needs_you";
  }
  switch (given.agent_state ?? "") {
    case "working":
    case "tool_use":
    case "reviewing": {
      return "working";
    }
    case "idle":
    case "error": {
      return "idle";
    }
    default: {
      return undefined;
    }
  }
}

/** The person's own `title` command, in the settings file `agy` keeps in their home. */
async function ownTitle(env: Env): Promise<string | null> {
  const text = await readText(join(homeOf(env), ".gemini", "antigravity-cli", "settings.json"));
  if (text === null) {
    return null;
  }
  try {
    const json: unknown = JSON.parse(text);
    return OwnSettings.parse(json).title?.command ?? null;
  } catch {
    return null;
  }
}
