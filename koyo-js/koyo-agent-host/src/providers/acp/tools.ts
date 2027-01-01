import type { Hunk, Item, ToolFamily } from "../../protocol/model";
import {
  BOUND,
  bounded,
  type Fields,
  fieldsOf,
  firstLine,
  mcpParts,
  tail,
  text,
  type ToolBody,
} from "../shared/bounds";
import { imageMime, type Picture } from "../shared/prompts";
import { diffHunks } from "./diff";
import type { ContentBlock, ToolCallContent, ToolCallDiff, ToolCallPayload } from "./schema";

/** Result of mapping an ACP tool call payload to a Koyo timeline body and status. */
export interface MappedTool {
  readonly body: ToolBody;
  readonly status: Item["status"];
  readonly command?: string | undefined;
}

/** Extracts the displayable tool name from an ACP `ToolCallPayload`. */
export function toolNameOf(call: ToolCallPayload): string | undefined {
  const metaName = call._meta?.["toolName"];
  if (typeof metaName === "string" && metaName !== "") {
    return metaName;
  }
  const { title } = call;
  return typeof title === "string" && title !== "" ? title : undefined;
}

/** Whether `server` names Koyo's standard ACP MCP server (`koyo`). */
export function isKoyoMcpServer(server: string): boolean {
  return server === "koyo";
}

/** Extracts an MCP `{ server, tool }` pair from tool metadata or name, if it is an MCP call. */
export function mcpTarget(
  call: ToolCallPayload,
  name: string,
  isOwnServer: (server: string) => boolean = isKoyoMcpServer,
): { readonly server: string; readonly tool: string } | undefined {
  const parts = mcpParts(name);
  if (parts !== undefined) {
    return parts;
  }
  const metaServer = call._meta?.["mcpServer"];
  if (typeof metaServer === "string" && metaServer !== "") {
    return { server: metaServer, tool: name };
  }
  const colon = /^([a-z0-9_-]+):([a-z0-9_-]+)$/u.exec(name);
  return colon?.[1] !== undefined && isOwnServer(colon[1]) && colon[2] !== undefined
    ? { server: colon[1], tool: colon[2] }
    : undefined;
}

/** Extracts a shell command string from raw tool input fields. */
export function commandOf(fields: Fields): string | undefined {
  return text(fields, "command") ?? text(fields, "cmd");
}

/** Extracts a file path from raw tool input fields. */
export function filePathOf(fields: Fields): string | undefined {
  return text(fields, "file_path") ?? text(fields, "path");
}

/** Extracts all ACP `diff` blocks from a tool call's content list. */
export function diffEntries(content: readonly ToolCallContent[] | undefined): ToolCallDiff[] {
  const found: ToolCallDiff[] = [];
  for (const entry of content ?? []) {
    if (entry.type === "diff") {
      found.push(entry);
    }
  }
  return found;
}

/** Maps an ACP tool kind and name to Koyo's `ToolFamily`. */
export function toolFamily(
  kind: string | null | undefined,
  name: string,
  call?: ToolCallPayload,
): ToolFamily {
  if (name.startsWith("mcp__") || (call !== undefined && mcpTarget(call, name) !== undefined)) {
    return "mcp";
  }
  switch (kind ?? "") {
    case "execute": { return "command"; }
    case "read": { return "read"; }
    case "edit":
    case "delete":
    case "move": { return "edit"; }
    case "search": { return "search"; }
    case "fetch": { return "web"; }
    case "think": { return "other"; }
    default: { return familyByName(name); }
  }
}

function familyByName(name: string): ToolFamily {
  const lower = name.toLowerCase();
  if (lower.includes("shell") || lower.includes("bash") || lower.includes("terminal")
    || lower.includes("command")) {
    return "command";
  }
  if (lower.includes("edit") || lower.includes("write") || lower.includes("replace")) {
    return "edit";
  }
  if (lower.includes("read") || lower.includes("view")) {
    return "read";
  }
  if (lower.includes("search") || lower.includes("grep") || lower.includes("glob")
    || lower.includes("find")) {
    return "search";
  }
  if (lower.includes("web") || lower.includes("fetch") || lower.includes("url")) {
    return "web";
  }
  return "other";
}

/** Extracts text from an ACP `ContentBlock`, if present. */
export function blockText(block: ContentBlock): string {
  switch (block.type) {
    case "text": { return block.text; }
    case "resource": { return block.resource.text ?? ""; }
    case "image":
    case "audio":
    case "resource_link":
    case "unknown": { return ""; }
  }
}

/** Converts an ACP `tool_call` or `tool_call_update` into a Koyo `ToolBody` and `ItemStatus`. */
export function mapToolCall(
  call: ToolCallPayload,
  previous?: ToolBody,
  declined = false,
): MappedTool {
  const prev = previous?.payload;
  const rawName = toolNameOf(call) ?? prev?.name ?? "Tool";
  const status: Item["status"] = declined ? "declined" : itemStatusOf(call.status);
  const hasKind = call.kind !== undefined && call.kind !== null;
  const family = hasKind || prev === undefined
    ? toolFamily(call.kind, rawName, call)
    : prev.family;
  const input = call.rawInput === undefined ? (prev?.input ?? null) : bounded(call.rawInput);
  const fields = fieldsOf(call.rawInput);
  const command = commandOf(fields);
  const files = [...new Set([...(prev?.files ?? []), ...extractFiles(call, fields)])];
  const label = toolLabel(call, rawName, { command, files, previous: prev?.label });
  const patch = extractPatch(call.content) ?? prev?.patch ?? null;
  const output = extractOutput(call.content, call.rawOutput) ?? prev?.output ?? null;
  const exitCode = family === "command"
    ? extractExitCode(call.rawOutput, call.status) ?? prev?.exitCode ?? null
    : null;
  const server = mcpTarget(call, rawName)?.server ?? prev?.server ?? null;
  return {
    body: {
      kind: "tool",
      payload: {
        name: rawName, family, label, input, output, exitCode, patch, files, server, images: [],
      },
    },
    status,
    command,
  };
}

function toolLabel(
  call: ToolCallPayload,
  name: string,
  ctx: {
    readonly command: string | undefined;
    readonly files: readonly string[];
    readonly previous: string | undefined;
  },
): string {
  if (call.title !== null && call.title !== undefined && call.title !== "") {
    return firstLine(call.title);
  }
  return ctx.command === undefined
    ? (ctx.previous ?? ctx.files[0] ?? firstLine(name))
    : firstLine(ctx.command);
}

function extractFiles(call: ToolCallPayload, fields: Fields): string[] {
  const found: string[] = [];
  for (const location of call.locations ?? []) {
    found.push(location.path);
  }
  for (const diff of diffEntries(call.content)) {
    found.push(diff.path);
  }
  const path = filePathOf(fields);
  if (path !== undefined) {
    found.push(path);
  }
  return found;
}

function extractPatch(content: readonly ToolCallContent[] | undefined): Hunk[] | null {
  const diffs = diffEntries(content);
  if (diffs.length === 0) {
    return null;
  }
  const hunks: Hunk[] = [];
  let room = BOUND;
  for (const diff of diffs) {
    if (room <= 0) {
      break;
    }
    const produced = diffHunks(diff.oldText, diff.newText, room);
    for (const hunk of produced) {
      hunks.push(hunk);
      for (const line of hunk.lines) {
        room -= line.length + 1;
      }
    }
  }
  return hunks.length === 0 ? null : hunks;
}

/** The pictures `content` has, of the types a chat shows (inline images or image resources). */
export function picturesIn(content: readonly ToolCallContent[] | undefined): Picture[] {
  return (content ?? []).flatMap((entry) => {
    if (entry.type !== "content") {
      return [];
    }
    if (entry.content.type === "image") {
      const mime = imageMime(entry.content.mimeType);
      return mime === undefined ? [] : [{ mime, data: entry.content.data }];
    }
    if (entry.content.type === "resource" && entry.content.resource.blob !== undefined) {
      const mime = imageMime(entry.content.resource.mimeType ?? "");
      return mime === undefined ? [] : [{ mime, data: entry.content.resource.blob }];
    }
    return [];
  });
}

function extractOutput(
  content: readonly ToolCallContent[] | undefined,
  rawOutput: unknown,
): string | null {
  const parts: string[] = [];
  for (const entry of content ?? []) {
    if (entry.type === "content") {
      const piece = blockText(entry.content);
      if (piece !== "") {
        parts.push(piece);
      }
    }
  }
  if (parts.length > 0) {
    return tail(parts.join("\n"));
  }
  if (typeof rawOutput === "string" && rawOutput !== "") {
    return tail(rawOutput);
  }
  const fields = fieldsOf(rawOutput);
  const stdout = text(fields, "stdout") ?? text(fields, "output");
  const stderr = text(fields, "stderr");
  const nonEmpty = [stdout, stderr].filter(
    (part): part is string => part !== undefined && part !== "",
  );
  const joined = nonEmpty.join("\n");
  return joined === "" ? null : tail(joined);
}

function extractExitCode(rawOutput: unknown, status: string | null | undefined): number | null {
  const fields = fieldsOf(rawOutput);
  const code = fields["exitCode"] ?? fields["exit_code"];
  if (typeof code === "number" && Number.isInteger(code)) {
    return code;
  }
  return status === "completed" ? 0 : null;
}

function itemStatusOf(status: string | null | undefined): Item["status"] {
  switch (status ?? "") {
    case "pending": { return "pending"; }
    case "in_progress": { return "running"; }
    case "completed": { return "completed"; }
    case "failed": { return "failed"; }
    default: { return "running"; }
  }
}
