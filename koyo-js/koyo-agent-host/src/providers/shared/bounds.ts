import { z } from "zod";

import type { Hunk, ToolFamily } from "../../protocol/model";
import type { ItemBody } from "../provider";

/** The most of a tool's input or output an item keeps. */
export const BOUND = 16 * 1024;
/** The most of any one string of a tool's input an item keeps. */
const FIELD_BOUND = 4 * 1024;
/** What a text or a patch says where it was cut and the rest left out. */
export const REST_NOT_KEPT = "(the rest isn't kept)";
/** A patch's line where it was cut: a line of context saying so. */
export const PATCH_CUT = ` ${REST_NOT_KEPT}`;

export type ToolBody = Extract<ItemBody, { kind: "tool" }>;
/** A tool's input as an item keeps it (`bounded`). */
export type Json = ToolBody["payload"]["input"];
/** A tool's input, by the names of its fields. */
export type Fields = Readonly<Record<string, unknown>>;

const AnyRecord = z.record(z.string(), z.unknown());
const AnyJson = z.json();

/** An MCP tool's server and its own name, from `mcp__<server>__<tool>`. */
export function mcpParts(name: string): { server: string; tool: string } | undefined {
  const match = /^mcp__(.+?)__(.+)$/u.exec(name);
  const [, server, tool] = match ?? [];
  return server === undefined || tool === undefined ? undefined : { server, tool };
}

/** A tool's input as fields; anything but an object has none. */
export function fieldsOf(input: unknown): Fields {
  const parsed = AnyRecord.safeParse(input);
  return parsed.success ? parsed.data : {};
}

/** The text in field `name`, when it holds text. */
export function text(fields: Fields, name: string): string | undefined {
  const value = fields[name];
  return typeof value === "string" ? value : undefined;
}

/** Splits text into lines; a trailing newline does not create an empty final line. */
export function splitLines(content: string): string[] {
  if (content === "") {
    return [];
  }
  const lines = content.split("\n");
  if (lines.at(-1) === "") {
    lines.pop();
  }
  return lines;
}

/** A new file's lines as one hunk of added lines, truncated once `maxBytes` is reached. */
export function addedHunk(lines: readonly string[], maxBytes: number = BOUND): Hunk {
  const kept: string[] = [];
  let room = maxBytes;
  for (const line of lines) {
    const marked = `+${line}`;
    room -= marked.length + 1;
    if (room < 0) {
      kept.push(PATCH_CUT);
      break;
    }
    kept.push(marked);
  }
  return {
    oldStart: 0,
    oldLines: 0,
    newStart: 1,
    newLines: lines.length,
    lines: kept,
  };
}

/** A patch as an item keeps it: whole lines up to `maxBytes`, then a line saying it was cut. */
export function boundedPatch(hunks: readonly Hunk[], maxBytes: number = BOUND): Hunk[] {
  const kept: Hunk[] = [];
  let room = maxBytes;
  for (const hunk of hunks) {
    const lines: string[] = [];
    for (const line of hunk.lines) {
      room -= line.length + 1;
      if (room < 0) {
        return [...kept, { ...hunk, lines: [...lines, PATCH_CUT] }];
      }
      lines.push(line);
    }
    kept.push(hunk);
  }
  return kept;
}

/** Standard approval drawer heading for a tool family, shared across providers. */
export function approvalTitle(family: ToolFamily, name: string, fallback?: string): string {
  switch (family) {
    case "command": {
      return "Run a command";
    }
    case "edit": {
      return "Edit a file";
    }
    case "read": {
      return "Read a file";
    }
    case "search": {
      return "Search files";
    }
    case "web": {
      return "Fetch a page";
    }
    case "mcp": {
      const parts = mcpParts(name);
      return parts === undefined ? `Use ${name}` : `Use ${parts.tool} from ${parts.server}`;
    }
    case "agent": {
      return "Start a subagent";
    }
    case "skill":
    case "todo":
    case "other": {
      return `Use ${fallback ?? name}`;
    }
  }
}

/** The end of `printed`, at most `BOUND` long, after a line saying the start was cut: what a
 * tool printed last matters most. */
export function tail(printed: string): string {
  return printed.length > BOUND ? `(the start isn't kept)\n${printed.slice(-BOUND)}` : printed;
}

/** The start of `value`, at most `limit` long, then a word that the rest was cut. */
export function head(value: string, limit: number = BOUND): string {
  return value.length > limit ? `${value.slice(0, limit)} ${REST_NOT_KEPT}` : value;
}

/** `input` in the JSON an item keeps: long strings cut, and the whole cut if still too long. */
export function bounded(input: unknown): Json {
  const parsed = AnyJson.safeParse(input);
  if (!parsed.success) {
    return null;
  }
  const shortened = shorten(parsed.data);
  const written = JSON.stringify(shortened);
  return written.length > BOUND ? head(written) : shortened;
}

function shorten(value: Json): Json {
  if (typeof value === "string") {
    return head(value, FIELD_BOUND);
  }
  if (Array.isArray(value)) {
    return value.map(shorten);
  }
  if (value !== null && typeof value === "object") {
    return Object.fromEntries(Object.entries(value).map(([key, each]) => [key, shorten(each)]));
  }
  return value;
}

/** The first line of `value`, up to 200 characters, without splitting the whole string. */
export function firstLine(value: string): string {
  const nl = value.indexOf("\n");
  return head(nl === -1 ? value : value.slice(0, nl), 200);
}
