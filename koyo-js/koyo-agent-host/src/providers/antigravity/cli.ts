import { join } from "node:path";

import { z } from "zod";

import type { Mode } from "../../protocol/model";
import { cliMode, type CliReport, type Koyo, NOTHING_REPORTED, ownArgs, reporter } from "../cli";
import type { Config } from "../provider";
import { type Env, homeOf } from "../shared/environment";
import { keepFile, readText, settingsJson } from "../shared/files";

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
 * Writes the session settings `antigravityCliArgs` names, for an `agy` that `koyo` started: its
 * `title` command is Koyo's reporter, with the person's own `title` command after it when
 * their settings have one. They're the session's alone: the person's settings file is read,
 * never written.
 */
export async function writeAntigravityFiles(folder: string, koyo: Koyo, env: Env): Promise<void> {
  const own = await ownTitle(env);
  const command = own === null
    ? reporter(koyo, "antigravity", TITLE)
    : `${reporter(koyo, "antigravity", TITLE_PASSED)} | ${own}`;
  const settings = { title: { type: "command", command } };
  await keepFile(sessionSettings(folder), settingsJson(settings));
}

/** What `agy` gives its `title` command, of what says something of the chat. */
const Given = z.object({
  conversation_id: z.string().optional(),
  conversation_title: z.string().optional(),
  agent_state: z.string().optional(),
  tool_confirmation_pending: z.boolean().optional(),
});
type Given = z.infer<typeof Given>;

/** The person's own settings, of which Koyo's session settings take the `title` command's place. */
const OwnSettings = z.object({
  title: z.object({ command: z.string().min(1) }).optional(),
});

/**
 * What `agy`'s `title` command, given `payload`, says of the chat, and what the reporter
 * prints: the conversation's title for `agy` to show, or `payload` as it came for the person's
 * own `title` command to read.
 */
export function antigravityReport(event: string, payload: unknown): CliReport {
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
