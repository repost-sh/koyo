import type { Place } from "../../place/place";
import type { Mode } from "../../protocol/model";
import type { Config, TurnInput } from "../provider";

/**
 * What an agent's system prompt is told of Koyo: the files a reply names are links,
 * which Koyo opens in a tab of their own when they're clicked, at the line a link names.
 */
export const KOYO_PROMPT =
  "Koyo shows your replies as Markdown, and opens a link to a file in a tab when it's "
  + "clicked. When you name a file, or a line in one, write it as a Markdown link whose target "
  + "is its path, relative to the working directory or absolute, with #L and the line number "
  + "for a line: [viewer/mod.rs](src/viewer/mod.rs), [mod.rs:42](src/viewer/mod.rs#L42). "
  + "Don't put these links in backticks.";

/**
 * What an agent is told while it has Koyo's tools (docs/chat.md O1): they show their work in
 * the window the person looks at, so the person's other browsers and terminals wait to be named.
 */
export const KOYO_TOOLS_PROMPT =
  "Koyo's own tools, the koyo MCP server, drive the window the person is looking at: use them "
  + "rather than other tools unless the person names another.\n"
  + "- A worktree: mcp__koyo__worktree_create, which makes it where Koyo keeps worktrees, on a "
  + "branch of its name, as Koyo's New Worktree does. Never git worktree or EnterWorktree. Your "
  + "working folder stays where it is: to work in the new worktree, start a chat there with "
  + "mcp__koyo__chat_create.\n"
  + "- A web page: mcp__koyo__tab_open with `kind: \"browser\"`, the `url`, and `select: true` "
  + "when they asked to see it, then the mcp__koyo__browser_* tools.\n"
  + "- A server, an app or a command the person asks you to run: mcp__koyo__terminal_open with a "
  + "`name` and the `command`, then mcp__koyo__terminal_wait and mcp__koyo__terminal_read, not "
  + "Bash in the background. Bash stays for your own short commands.";

/**
 * What Koyo adds to a provider's own CLI's instructions while Koyo's tools are on: how to use
 * them, so nothing while the chat has none. Koyo's Markdown view isn't the CLI's.
 */
export function koyoCliInstructions(config: Config): string | null {
  return config.koyoTools === null ? null : KOYO_TOOLS_PROMPT;
}

/**
 * Joins Koyo's base prompt, Koyo's tools' instructions while the chat has them (`tools`), and any
 * provider extras.
 */
export function koyoSystemPrompt(
  tools: boolean,
  ...extras: readonly (string | null | undefined)[]
): string {
  const parts: string[] = [KOYO_PROMPT];
  if (tools) {
    parts.push(KOYO_TOOLS_PROMPT);
  }
  for (const part of extras) {
    if (part !== null && part !== undefined && part !== "") {
      parts.push(part);
    }
  }
  return parts.join("\n\n");
}

/**
 * The tools of Koyo's MCP server that only read, its `read` and `terminal.read` scopes', which
 * run without asking as the agent's own reads do.
 */
export const KOYO_READS: readonly string[] = [
  "app_status",
  "project_list",
  "worktree_branches",
  "worktree_list",
  "tab_list",
  "chat_list",
  "chat_choices",
  "chat_read",
  "settings_get",
  "activity_list",
  "claude_accounts_list",
  "google_accounts_list",
  "browser_list",
  "browser_read",
  "browser_snapshot",
  "browser_console",
  "browser_network",
  "browser_screenshot",
  "browser_wait",
  "desktop_windows",
  "desktop_screenshot",
  "desktop_snapshot",
  "desktop_wait",
  "device_list",
  "device_screenshot",
  "device_snapshot",
  "device_wait",
  "device_apps",
  "terminal_list",
  "terminal_read",
  "terminal_wait",
  "terminal_control",
  "terminal_log",
];

/** Fast membership lookup for read-only Koyo MCP tools. */
const KOYO_READ_SET: ReadonlySet<string> = new Set(KOYO_READS);

/**
 * Whether a chat's agent runs `tool` of Koyo's without asking the person, in the permission
 * mode the chat is in: its reads always, and all of it where the person has the agent act on
 * its own. One rule for a chat in Koyo's chat view and one in its provider's own CLI. What
 * Koyo deletes or discards, it confirms in its own window in any mode.
 */
export function koyoToolRunsUnasked(tool: string, mode: Mode | null): boolean {
  return KOYO_READ_SET.has(tool) || mode === "auto" || mode === "full_access";
}

/**
 * The tools of Koyo's MCP server a chat is kept from: deleting a worktree, which an agent
 * isn't granted, and launching Koyo, which a chat would do only once the person quit it.
 */
export const KOYO_WITHHELD: readonly string[] = ["worktree_delete", "app_launch"];

export type ImageMime = "image/png" | "image/jpeg" | "image/gif" | "image/webp";

/** The image MIME types sent inline as base64 content blocks across providers. */
export function imageMime(mime: string): ImageMime | undefined {
  switch (mime) {
    case "image/png":
    case "image/jpeg":
    case "image/gif":
    case "image/webp": {
      return mime;
    }
    default: {
      return undefined;
    }
  }
}

/** Provider-agnostic turn prompt: inline base64 images plus combined text and file paths. */
export interface PreparedPrompt {
  readonly images: readonly { readonly mime: ImageMime; readonly data: string }[];
  readonly text: string;
}

/**
 * Reads supported image attachments concurrently as base64 and appends remaining attachment paths
 * to the prompt text using Koyo's `[Attached file: <path>]` convention.
 */
export async function preparePrompt(
  turn: TurnInput,
  supportsImages = true,
): Promise<PreparedPrompt> {
  const pictures: { readonly path: string; readonly mime: ImageMime }[] = [];
  const otherFiles: string[] = [];
  for (const attachment of turn.attachments) {
    const mime = inlineMime(attachment.mime, supportsImages);
    if (mime === undefined) {
      otherFiles.push(`\n[Attached file: ${attachment.path}]`);
    } else {
      pictures.push({ path: attachment.path, mime });
    }
  }
  const images = await Promise.all(pictures.map(async ({ path, mime }) => {
    const data = Buffer.from(await Bun.file(path).arrayBuffer()).toString("base64");
    return { mime, data };
  }));
  return { images, text: `${turn.text}${otherFiles.join("")}`.trim() };
}

/**
 * Puts the files `turn` names by path, every attachment `preparePrompt` doesn't hold inline, at
 * the same paths in `place`, where the agent that's told them reads them.
 */
export async function carryAttachments(
  place: Place,
  turn: TurnInput,
  supportsImages: boolean,
): Promise<void> {
  const named = turn.attachments.filter((attachment) => {
    return inlineMime(attachment.mime, supportsImages) === undefined;
  });
  await Promise.all(named.map(async ({ path }) => {
    await place.carry(path);
  }));
}

/** The type an attachment of type `mime` goes inline as; none for one named by its path. */
function inlineMime(mime: string, supportsImages: boolean): ImageMime | undefined {
  return supportsImages ? imageMime(mime) : undefined;
}
