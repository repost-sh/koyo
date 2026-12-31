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
  + "Don't put these links in backticks. To show the person a picture, write it as a Markdown "
  + "image whose target is its file's path, ![what it shows](/path/to/picture.png): they see it "
  + "in the chat, on their phone too.";

/**
 * What an agent is told while it has Koyo's tools (docs/chat.md O1): they show their work in
 * the window the person looks at, so the person's other browsers and terminals wait to be named.
 */
export const KOYO_TOOLS_PROMPT =
  "Prefer Koyo's own tools, the koyo MCP server, for what they do, unless the person names "
  + "another: they act in the window the person is looking at. Make a worktree with "
  + "worktree_create, never git worktree or EnterWorktree; open a web page with tab_open and "
  + "use the browser_ tools on it; run a server, an app or anything the person should see with "
  + "terminal_open. Bash stays for your own short commands.";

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
  "tab_list",
  "chat_list",
  "chat_choices",
  "chat_read",
  "settings_get",
  "activity_list",
  "accounts_list",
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
export type AudioMime =
  | "audio/mpeg"
  | "audio/wav"
  | "audio/mp4"
  | "audio/aac"
  | "audio/ogg"
  | "audio/opus"
  | "audio/flac"
  | "audio/webm";
export type ResourceMime = "application/pdf" | "video/mp4" | "video/webm" | "video/quicktime";

const MAX_INLINE_FILE_BYTES = 20 * 1024 * 1024;
const MAX_INLINE_TOTAL_BYTES = 30 * 1024 * 1024;

const EXT_MIMES: Readonly<Record<string, string>> = {
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".jpeg": "image/jpeg",
  ".gif": "image/gif",
  ".webp": "image/webp",
  ".pdf": "application/pdf",
  ".mp3": "audio/mpeg",
  ".wav": "audio/wav",
  ".m4a": "audio/mp4",
  ".aac": "audio/aac",
  ".ogg": "audio/ogg",
  ".opus": "audio/opus",
  ".flac": "audio/flac",
  ".mp4": "video/mp4",
  ".webm": "video/webm",
  ".mov": "video/quicktime",
};

/** Infers a known multimodal MIME type from `path` when `mime` is generic or empty. */
export function resolveAttachmentMime(path: string, mime: string): string {
  if (mime !== "" && mime !== "application/octet-stream") {
    return mime;
  }
  const dot = path.lastIndexOf(".");
  return dot < 0 ? mime : (EXT_MIMES[path.slice(dot).toLowerCase()] ?? mime);
}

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

/** The audio MIME types sent inline when the peer advertises `promptCapabilities.audio`. */
export function audioMime(mime: string): AudioMime | undefined {
  switch (mime) {
    case "audio/mpeg":
    case "audio/wav":
    case "audio/mp4":
    case "audio/aac":
    case "audio/ogg":
    case "audio/opus":
    case "audio/flac":
    case "audio/webm": {
      return mime;
    }
    default: {
      return undefined;
    }
  }
}

/** PDF and video MIME types sent as embedded resource blobs when `embeddedContext` is enabled. */
export function resourceMime(mime: string): ResourceMime | undefined {
  switch (mime) {
    case "application/pdf":
    case "video/mp4":
    case "video/webm":
    case "video/quicktime": {
      return mime;
    }
    default: {
      return undefined;
    }
  }
}

/** A picture as providers send and give one: its type and its bytes, base64. */
export interface Picture {
  readonly mime: ImageMime;
  readonly data: string;
}

/** An audio attachment sent inline as base64. */
export interface AudioClip {
  readonly mime: AudioMime;
  readonly data: string;
}

/** A PDF or video attachment sent as an embedded ACP resource blob. */
export interface EmbeddedResource {
  readonly uri: string;
  readonly mime: ResourceMime;
  readonly blob: string;
}

/** Multimodal attachment capabilities advertised by a session peer. */
export interface PromptCapabilities {
  readonly images: boolean;
  readonly audio?: boolean;
  readonly embeddedContext?: boolean;
}

/** Provider-agnostic turn prompt: inline media blocks plus combined text and file paths. */
export interface PreparedPrompt {
  readonly images: readonly Picture[];
  readonly audio: readonly AudioClip[];
  readonly resources: readonly EmbeddedResource[];
  readonly text: string;
}

type InlineKind =
  | { readonly kind: "image"; readonly mime: ImageMime }
  | { readonly kind: "audio"; readonly mime: AudioMime }
  | { readonly kind: "resource"; readonly mime: ResourceMime };

function normalizeCaps(input: boolean | PromptCapabilities): PromptCapabilities {
  return typeof input === "boolean"
    ? { images: input, audio: false, embeddedContext: false }
    : input;
}

function classifyInline(
  path: string,
  rawMime: string,
  caps: PromptCapabilities,
): InlineKind | undefined {
  const mime = resolveAttachmentMime(path, rawMime);
  if (caps.images) {
    const img = imageMime(mime);
    if (img !== undefined) {
      return { kind: "image", mime: img };
    }
  }
  if (caps.audio === true) {
    const audio = audioMime(mime);
    if (audio !== undefined) {
      return { kind: "audio", mime: audio };
    }
  }
  if (caps.embeddedContext === true) {
    const resource = resourceMime(mime);
    if (resource !== undefined) {
      return { kind: "resource", mime: resource };
    }
  }
  return undefined;
}

interface InlineAttachment {
  readonly path: string;
  readonly kind: InlineKind;
}

interface PartitionedAttachments {
  readonly inline: readonly InlineAttachment[];
  readonly pathRefs: readonly string[];
}

/**
 * Classifies `turn.attachments` into inline media (checking file size via `stat` first without
 * loading oversized files into RAM) vs path references (`[Attached file: <path>]`).
 */
async function partitionAttachments(
  turn: TurnInput,
  capabilities: boolean | PromptCapabilities,
  strict: boolean,
): Promise<PartitionedAttachments> {
  const caps = normalizeCaps(capabilities);
  const inline: InlineAttachment[] = [];
  const pathRefs: string[] = [];
  let totalBytes = 0;

  for (const attachment of turn.attachments) {
    const classified = classifyInline(attachment.path, attachment.mime, caps);
    if (classified === undefined) {
      pathRefs.push(attachment.path);
      continue;
    }
    const size = await attachmentSize(attachment.path, strict);
    if (size === null) {
      continue;
    }
    if (size > MAX_INLINE_FILE_BYTES || totalBytes + size > MAX_INLINE_TOTAL_BYTES) {
      pathRefs.push(attachment.path);
      continue;
    }
    totalBytes += size;
    inline.push({ path: attachment.path, kind: classified });
  }
  return { inline, pathRefs };
}

async function attachmentSize(path: string, strict: boolean): Promise<number | null> {
  if (strict) {
    return (await Bun.file(path).stat()).size;
  }
  try {
    return (await Bun.file(path).stat()).size;
  } catch {
    return null;
  }
}

/**
 * Reads supported multimodal attachments concurrently as base64 (within inline byte limits) and
 * appends remaining attachment paths using Koyo's `[Attached file: <path>]` convention.
 */
export async function preparePrompt(
  turn: TurnInput,
  capabilities: boolean | PromptCapabilities = true,
): Promise<PreparedPrompt> {
  const { inline, pathRefs } = await partitionAttachments(turn, capabilities, true);
  const encoded = await Promise.all(inline.map(async ({ path, kind }) => {
    const data = Buffer.from(await Bun.file(path).arrayBuffer()).toString("base64");
    return { path, kind, data };
  }));
  const images: Picture[] = [];
  const audio: AudioClip[] = [];
  const resources: EmbeddedResource[] = [];
  for (const { path, kind, data } of encoded) {
    if (kind.kind === "image") {
      images.push({ mime: kind.mime, data });
    } else if (kind.kind === "audio") {
      audio.push({ mime: kind.mime, data });
    } else {
      resources.push({ uri: `file://${path}`, mime: kind.mime, blob: data });
    }
  }
  const otherFiles = pathRefs.map((path) => `\n[Attached file: ${path}]`).join("");
  return { images, audio, resources, text: `${turn.text}${otherFiles}`.trim() };
}

/**
 * Puts the files `turn` names by path, every attachment `preparePrompt` doesn't hold inline, at
 * the same paths in `place`, where the agent that's told them reads them.
 */
export async function carryAttachments(
  place: Place,
  turn: TurnInput,
  capabilities: boolean | PromptCapabilities,
): Promise<void> {
  const { pathRefs } = await partitionAttachments(turn, capabilities, false);
  await Promise.all(pathRefs.map(async (path) => {
    await place.carry(path);
  }));
}
