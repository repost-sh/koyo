import type { Hunk, ToolFamily } from "../../protocol/model";
import { diffHunks } from "../acp/diff";
import { commandOf, type MappedTool, mcpTarget, toolNameOf } from "../acp/mapping";
import type { ToolCallPayload } from "../acp/schema";
import {
  addedHunk,
  BOUND,
  type Fields,
  fieldsOf,
  firstLine,
  splitLines,
  text,
  type ToolBody,
} from "../shared/bounds";

const DOUBLE_UNDERSCORE_MCP = /^([a-z0-9][a-z0-9_-]*)__([a-z0-9][a-z0-9_-]*)$/u;
const EXECUTE_TITLE = /^Execute\s+`([\s\S]+)`$/u;

const KNOWN_GROK_TOOLS = new Set([
  "run_terminal_command",
  "read_file",
  "search_replace",
  "write",
  "list_dir",
  "grep",
  "web_fetch",
  "web_search",
  "x_keyword_search",
  "x_semantic_search",
  "todo_write",
  "spawn_subagent",
  "get_command_or_subagent_output",
  "wait_commands_or_subagents",
  "kill_command_or_subagent",
  "workflow",
  "monitor",
  "scheduler_create",
  "scheduler_delete",
  "scheduler_list",
  "enter_plan_mode",
  "exit_plan_mode",
  "ask_user_question",
  "search_tool",
  "use_tool",
  "image_gen",
  "image_edit",
  "image_to_video",
  "reference_to_video",
  "send_feedback",
]);

/** Extracts Grok's canonical tool name from `_meta["x.ai/tool"].name` or `toolNameOf`. */
export function grokToolName(call: ToolCallPayload): string | undefined {
  const xaiTool = fieldsOf(call._meta?.["x.ai/tool"]);
  const metaName = text(xaiTool, "name");
  return metaName === undefined || metaName === "" ? toolNameOf(call) : metaName;
}

/** Normalizes a Grok tool name to lowercase snake_case without optional prefix. */
export function canonicalGrokTool(raw: string | undefined): string {
  return raw === undefined ? "" : raw.trim().toLowerCase();
}

/** Parses Grok's `<server>__<tool>` or `mcp__<server>__<tool>` MCP tool naming. */
export function grokMcpTarget(
  call: ToolCallPayload,
  name: string,
  fields?: Fields,
): { readonly server: string; readonly tool: string } | undefined {
  const standard = mcpTarget(call, name);
  if (standard !== undefined) {
    return standard;
  }
  const canonical = canonicalGrokTool(name);
  if (canonical === "use_tool") {
    const wrapped = text(fields ?? fieldsOf(call.rawInput), "tool_name");
    return wrapped === undefined ? undefined : parseGrokMcpName(wrapped);
  }
  return parseGrokMcpName(name);
}

/** Extracts Koyo's MCP tool name when `call` targets Koyo's session MCP server in Grok. */
export function grokKoyoTool(call: ToolCallPayload, name: string): string | undefined {
  const target = grokMcpTarget(call, grokToolName(call) ?? name);
  return target?.server === "koyo" ? target.tool : undefined;
}

/** Applies Grok-specific tool normalization onto a vendor-neutral ACP mapped tool call. */
export function mapGrokTool(
  call: ToolCallPayload,
  mapped: MappedTool,
  previous?: ToolBody,
): MappedTool {
  const prev = previous?.payload;
  const { payload } = mapped.body;
  const fields = fieldsOf(call.rawInput);
  const resolvedName = resolveToolName(call, fields, prev?.name, payload.name);
  const canonical = canonicalGrokTool(resolvedName);
  const mcp = grokMcpTarget(call, resolvedName, fields);
  const family = resolveFamily(canonical, mcp !== undefined, payload.family, prev?.family);
  const extraFiles = grokFiles(fields);
  const files = extraFiles.length === 0
    ? payload.files
    : [...new Set([...payload.files, ...extraFiles])];
  const patch = payload.patch ?? synthesizePatch(canonical, fields);
  const label = grokLabel(call, fields, {
    canonical,
    mcp,
    files,
    fallback: payload.label,
    previous: prev?.label,
  });
  return {
    body: {
      kind: "tool",
      payload: {
        ...payload,
        name: resolvedName,
        family,
        label,
        files,
        patch,
        server: mcp?.server ?? payload.server,
      },
    },
    status: mapped.status,
    command: mapped.command ?? commandOf(fields),
  };
}

function parseGrokMcpName(
  name: string,
): { readonly server: string; readonly tool: string } | undefined {
  if (KNOWN_GROK_TOOLS.has(name.toLowerCase())) {
    return undefined;
  }
  const match = DOUBLE_UNDERSCORE_MCP.exec(name);
  return match?.[1] === undefined || match[2] === undefined
    ? undefined
    : { server: match[1], tool: match[2] };
}

function resolveToolName(
  call: ToolCallPayload,
  fields: Fields,
  previous: string | undefined,
  fallback: string,
): string {
  const metaName = text(fieldsOf(call._meta?.["x.ai/tool"]), "name");
  if (metaName !== undefined && metaName !== "") {
    return metaName;
  }
  if (previous !== undefined && (KNOWN_GROK_TOOLS.has(previous.toLowerCase())
    || parseGrokMcpName(previous) !== undefined)) {
    return previous;
  }
  const variant = text(fields, "variant");
  if (variant === "Task") {
    return "spawn_subagent";
  }
  if (variant === "Bash") {
    return "run_terminal_command";
  }
  return fallback;
}

function resolveFamily(
  canonical: string,
  isMcp: boolean,
  mapped: ToolFamily,
  previous: ToolFamily | undefined,
): ToolFamily {
  if (isMcp) {
    return "mcp";
  }
  const native = nativeGrokFamily(canonical);
  return native ?? previous ?? mapped;
}

function nativeGrokFamily(canonical: string): ToolFamily | undefined {
  switch (canonical) {
    case "run_terminal_command":
    case "monitor": {
      return "command";
    }
    case "read_file": {
      return "read";
    }
    case "search_replace":
    case "write": {
      return "edit";
    }
    case "list_dir":
    case "grep":
    case "search_tool": {
      return "search";
    }
    case "web_fetch":
    case "web_search":
    case "x_keyword_search":
    case "x_semantic_search": {
      return "web";
    }
    case "todo_write": {
      return "todo";
    }
    case "spawn_subagent":
    case "get_command_or_subagent_output":
    case "wait_commands_or_subagents":
    case "kill_command_or_subagent":
    case "workflow":
    case "enter_plan_mode":
    case "exit_plan_mode": {
      return "agent";
    }
    default: {
      return undefined;
    }
  }
}

function grokFiles(fields: Fields): string[] {
  const path = text(fields, "target_file") ?? text(fields, "target_directory");
  return path === undefined || path === "" ? [] : [path];
}

function synthesizePatch(canonical: string, fields: Fields): Hunk[] | null {
  if (canonical === "search_replace") {
    const before = text(fields, "old_string");
    const after = text(fields, "new_string");
    if (before !== undefined && after !== undefined) {
      const hunks = diffHunks(before, after, BOUND);
      return hunks.length === 0 ? null : hunks;
    }
  }
  if (canonical === "write") {
    const content = text(fields, "content");
    if (content !== undefined) {
      return [addedHunk(splitLines(content), BOUND)];
    }
  }
  return null;
}

function grokLabel(
  call: ToolCallPayload,
  fields: Fields,
  ctx: {
    readonly canonical: string;
    readonly mcp: { readonly server: string; readonly tool: string } | undefined;
    readonly files: readonly string[];
    readonly fallback: string;
    readonly previous: string | undefined;
  },
): string {
  if (ctx.mcp !== undefined) {
    return `${ctx.mcp.server}: ${firstLine(ctx.mcp.tool)}`;
  }
  const specific = specificLabel(ctx.canonical, fields, ctx.files);
  if (specific !== undefined) {
    return firstLine(specific);
  }
  if (call.title !== null && call.title !== undefined && call.title !== "") {
    const cleaned = cleanTitle(call.title);
    if (canonicalGrokTool(cleaned) !== ctx.canonical) {
      return firstLine(cleaned);
    }
  }
  return ctx.previous === undefined || canonicalGrokTool(ctx.previous) === ctx.canonical
    ? ctx.fallback
    : ctx.previous;
}

function specificLabel(
  canonical: string,
  fields: Fields,
  files: readonly string[],
): string | undefined {
  switch (canonical) {
    case "run_terminal_command":
    case "monitor": {
      return text(fields, "description") ?? commandOf(fields);
    }
    case "read_file":
    case "search_replace":
    case "write":
    case "list_dir": {
      return files[0];
    }
    case "grep": {
      const pattern = text(fields, "pattern");
      const path = text(fields, "path");
      if (pattern !== undefined) {
        return path === undefined ? pattern : `${pattern} in ${path}`;
      }
      return undefined;
    }
    case "web_fetch": {
      return text(fields, "url");
    }
    case "web_search":
    case "x_keyword_search":
    case "x_semantic_search":
    case "search_tool": {
      return text(fields, "query");
    }
    case "spawn_subagent": {
      return text(fields, "description");
    }
    case "enter_plan_mode": {
      return "Entered plan mode";
    }
    case "exit_plan_mode": {
      return "Plan ready for review";
    }
    default: {
      return undefined;
    }
  }
}

function cleanTitle(title: string): string {
  const execMatch = EXECUTE_TITLE.exec(title.trim());
  return execMatch?.[1] ?? title;
}
