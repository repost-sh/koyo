import { join } from "node:path";

import { z } from "zod";

import { errorMessage, log } from "../../log";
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
import { KOYO_READS, KOYO_TOOLS_PROMPT, KOYO_WITHHELD } from "../shared/prompts";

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
 * Which of `agy`'s MCP servers is the chat's Koyo. The person may have Koyo's server in
 * their own `agy` configuration too, called koyo, which reaches Koyo as a client from outside
 * and not as the chat's agent: without this, the instructions' "koyo MCP server" is that one.
 */
const WHICH_SERVER = `In this chat, Koyo's MCP server is the one listed as ${SERVER}, from Koyo's `
  + `plugin. Where what follows names a tool mcp__koyo__<tool>, call <tool> on ${SERVER}, and `
  + "on no other server, one named koyo included.";
/** `agy`'s permission rule for `tool` of the chat's Koyo. */
const rule = (tool: string): string => `mcp(${SERVER}/${tool})`;
/** The tools of Koyo's that only read, which a chat's `agy` runs without asking. */
const READ_RULES = KOYO_READS.map(rule);
/** The tools of Koyo's a chat is kept from. */
const WITHHELD_RULES = KOYO_WITHHELD.map(rule);
/** The hook `agy` runs as a conversation starts, which the plugin has report to the host. */
const SESSION_START = "SessionStart";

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

/**
 * The arguments a chat's `agy` starts with, in `conversation` if it's in one: Koyo's first and
 * the person's last. `agy` takes no MCP server and no instructions for one session, so the
 * chat has neither of Koyo's.
 */
export function antigravityCliArgs(
  conversation: string | null,
  config: Config,
  folder: string,
): string[] {
  return [
    ...(conversation === null ? [] : ["--conversation", conversation]),
    "--settings",
    sessionSettings(folder),
    ...modeArgs(cliMode(config, "antigravity")),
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
 * Writes the session settings `antigravityCliArgs` names, for the `agy` at `bin` that
 * `chat`'s Koyo starts. Its `title` command is Koyo's reporter, with the person's own `title`
 * command after it when their settings have one. While the chat has Koyo's tools, the ones
 * that only read are allowed without asking and two are denied, as in Claude Code, beside the
 * person's own permission rules, of which a deny or an ask still comes first. The settings are the
 * session's alone: the person's settings file is read, never written. Koyo's plugin, if
 * `agy` has it, is brought up to this Koyo: another Koyo, or this one from elsewhere, may have
 * installed it.
 */
export async function prepareAntigravity(
  chat: CliChat,
  bin: CliBin,
  config: Config,
): Promise<void> {
  await Promise.all([writeSessionSettings(chat, bin.env, config), keepPlugin(chat, bin)]);
}

async function writeSessionSettings(chat: CliChat, env: Env, config: Config): Promise<void> {
  const own = await ownSettings(env);
  const title = own.title?.command;
  const command = title === undefined
    ? reporter(chat.koyo, "antigravity", TITLE)
    : `${reporter(chat.koyo, "antigravity", TITLE_PASSED)} | ${title}`;
  const settings = { title: { type: "command", command } };
  const told = config.koyoTools === null
    ? settings
    : { ...settings, permissions: withKoyos(own.permissions) };
  await keepFile(sessionSettings(chat.files), settingsJson(told));
}

async function keepPlugin(chat: CliChat, bin: CliBin): Promise<void> {
  const has = await installed(bin);
  if (has !== null && await differs(has.path, chat.koyo)) {
    await installPlugin(chat.koyo, chat.files, bin);
  }
}

/**
 * The hook command that reports `event` to the host from a chat's `agy`, and from any other
 * answers `agy` with nothing, without starting Koyo: the shell sees whose session it is.
 */
function chatHook(koyo: Koyo, event: string): string {
  const report = `exec ${reporter(koyo, "antigravity", event)}`;
  const script = `if [ -n "\${${CHAT_ENV}-}" ]; then ${report}; else printf '{}\\n'; fi`;
  return `/bin/sh -c ${shellQuoted(script)}`;
}

/**
 * Koyo's plugin for `agy`, as the files of its folder. `agy` takes no MCP server and no
 * instructions for one session, only from a plugin, which it loads in every session, so the
 * plugin does nothing in one that isn't a chat of Koyo's: its MCP server serves Koyo's tools
 * to a chat's `agy` alone (`koyo mcp --chat`), and its hook tells the host of each
 * conversation that starts in a chat, which answers with what Koyo adds to its instructions.
 */
function pluginFiles(koyo: Koyo): Record<string, string> {
  const manifest = {
    name: PLUGIN,
    displayName: "Koyo",
    version: "1.0.0",
    description: "Koyo's tools and instructions, for the chats Koyo runs in agy.",
  };
  const server = {
    command: koyo.program,
    args: ["mcp", "--chat"],
    env: { KOYO_DATA_DIR: koyo.dataDir },
  };
  const hook = {
    type: "command",
    command: chatHook(koyo, SESSION_START),
    timeout: HOOK_SECONDS,
  };
  return {
    "plugin.json": settingsJson(manifest),
    "mcp_config.json": settingsJson({ mcpServers: { [PLUGIN]: server } }),
    "hooks.json": settingsJson({ [PLUGIN]: { enabled: true, [SESSION_START]: [hook] } }),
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
});
type Given = z.infer<typeof Given>;

/**
 * The person's own settings, of what Koyo's session settings take the place of: the `title`
 * command, and the permission rules, which the session's hold too. One of the two that can't
 * be read is none, and the other stands.
 */
const OwnSettings = z.object({
  title: z.object({ command: z.string().min(1) }).optional().catch(undefined),
  permissions: z.looseObject({
    allow: z.array(z.string()).optional(),
    deny: z.array(z.string()).optional(),
  }).optional().catch(undefined),
});
type OwnSettings = z.infer<typeof OwnSettings>;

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

/**
 * What `agy` said of the chat by `event`, given `payload`. Its `title` command says what the
 * session is doing, and the reporter prints the conversation's title for `agy` to show, or
 * `payload` as it came for the person's own `title` command to read.
 */
export function antigravityReport(event: string, payload: unknown, config: Config): CliReport {
  if (event === SESSION_START) {
    return started(payload, config);
  }
  if (event !== TITLE && event !== TITLE_PASSED) {
    return NOTHING_REPORTED;
  }
  const parsed = Given.safeParse(payload);
  const given = parsed.success ? parsed.data : {};
  const title = filled(given.conversation_title)?.slice(0, TITLE_LENGTH);
  return {
    state: stateOf(given),
    conversation: filled(given.conversation_id),
    title,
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

/** The person's own permission rules with Koyo's beside them: its reads allowed, two denied. */
function withKoyos(own: OwnSettings["permissions"]): object {
  return {
    ...own,
    allow: [...own?.allow ?? [], ...READ_RULES],
    deny: [...own?.deny ?? [], ...WITHHELD_RULES],
  };
}

/** The person's own settings, in the file `agy` keeps in their home; none it can't read. */
async function ownSettings(env: Env): Promise<OwnSettings> {
  const text = await readText(join(homeOf(env), ".gemini", "antigravity-cli", "settings.json"));
  if (text === null) {
    return {};
  }
  try {
    const json: unknown = JSON.parse(text);
    return OwnSettings.parse(json);
  } catch {
    return {};
  }
}
