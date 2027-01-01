import type { ToolFamily } from "../../protocol/model";
import { filePathOf, type MappedTool, mcpTarget, toolFamily } from "../acp/mapping";
import type { ToolCallPayload } from "../acp/schema";
import {
  bounded,
  type Fields,
  fieldsOf,
  firstLine,
  tail,
  text,
  type ToolBody,
} from "../shared/bounds";

const HEADING_LINE = /^[ \t]*#\s+(.+?)\s*$/mu;
const KOYO_SESSION_SERVER = /^koyo_[0-9a-f]{8}$/u;

/** Normalizes an Antigravity tool name (stripping optional server prefix and leading `Run `). */
export function canonicalToolName(raw: string | undefined): string {
  if (raw === undefined) {
    return "";
  }
  const stripped = raw.includes(":") ? (raw.split(":").at(-1) ?? raw) : raw;
  return stripped.trim().toLowerCase().replace(/^run\s+/u, "");
}

/** Extracts Antigravity's native `CommandLine` argument when present. */
export function antigravityCommandOf(fields: Fields): string | undefined {
  return text(fields, "CommandLine");
}

/** Extracts Antigravity's native `Path` or `TargetFile` argument when present. */
export function antigravityPathOf(fields: Fields): string | undefined {
  return text(fields, "Path") ?? text(fields, "TargetFile");
}

/** Returns the first `# ` Markdown heading line in `markdown`, trimmed. */
export function markdownHeading(markdown: string): string | undefined {
  const match = HEADING_LINE.exec(markdown);
  const heading = match?.[1]?.trim();
  return heading === undefined || heading === "" ? undefined : heading;
}

/** Whether `server` names Koyo's session MCP server (plain `koyo` or `agy`'s `koyo_<8hex>`). */
export function isAntigravityKoyoServer(server: string): boolean {
  return server === "koyo" || KOYO_SESSION_SERVER.test(server);
}

/** Extracts Koyo's MCP tool name when `call` targets Koyo's session MCP server in `agy acp`. */
export function antigravityKoyoTool(call: ToolCallPayload, name: string): string | undefined {
  const target = mcpTarget(call, name, isAntigravityKoyoServer);
  if (target !== undefined && isAntigravityKoyoServer(target.server)) {
    return target.tool;
  }
  if (canonicalToolName(name) === "call_mcp_tool") {
    const proxy = mcpProxy(fieldsOf(call.rawInput));
    if (proxy.server !== undefined && proxy.tool !== undefined
      && isAntigravityKoyoServer(proxy.server)) {
      return proxy.tool;
    }
  }
  return undefined;
}

/** Applies Antigravity-specific tool formatting onto a vendor-neutral ACP mapped tool call. */
export function mapAntigravityTool(
  call: ToolCallPayload,
  mapped: MappedTool,
  previous?: ToolBody,
): MappedTool {
  const prev = previous?.payload;
  const { payload } = mapped.body;
  const canonical = canonicalToolName(payload.name);
  const fields = fieldsOf(call.rawInput);
  if (canonical === "exit_plan_mode" || canonical === "enter_plan_mode") {
    const spec = { rawName: payload.name, canonical, fields, input: payload.input };
    return { body: mapPlanHandoff(spec, prev), status: mapped.status };
  }
  if (canonical === "call_mcp_tool") {
    return { body: mapMcpProxy(fields, payload), status: mapped.status };
  }
  const family = nativeFamily(canonical) ?? payload.family;
  const path = antigravityPathOf(fields);
  const files = path === undefined ? payload.files : [...new Set([...payload.files, path])];
  const label = nativeLabel(call, fields, { canonical, family, fallback: payload.label });
  const server = mcpTarget(call, payload.name, isAntigravityKoyoServer)?.server ?? payload.server;
  return {
    body: {
      kind: "tool",
      payload: { ...payload, family, label, files, server },
    },
    status: mapped.status,
    command: antigravityCommandOf(fields) ?? mapped.command,
  };
}

/** Formats a tool call entry from an Antigravity child `transcript_full.jsonl` log. */
export function antigravityTranscriptTool(name: string, args: unknown): ToolBody {
  const fields = fieldsOf(args);
  const canonical = canonicalToolName(name);
  const isProxy = canonical === "call_mcp_tool";
  const path = isProxy ? undefined : (antigravityPathOf(fields) ?? filePathOf(fields));
  const family = isProxy ? "mcp" : (nativeFamily(canonical) ?? toolFamily(undefined, name));
  const server = isProxy ? (mcpProxy(fields).server ?? null) : null;
  return {
    kind: "tool",
    payload: {
      name,
      family,
      label: formatTranscriptLabel(name, canonical, fields, family),
      input: args === undefined ? null : bounded(args),
      output: null,
      exitCode: null,
      patch: null,
      files: path === undefined ? [] : [path],
      server,
      images: [],
    },
  };
}

/** Concise one-line label for an Antigravity transcript tool call. */
export function transcriptLabel(name: string, args: unknown): string {
  const fields = fieldsOf(args);
  const canonical = canonicalToolName(name);
  return formatTranscriptLabel(name, canonical, fields, nativeFamily(canonical));
}

function formatTranscriptLabel(
  name: string,
  canonical: string,
  fields: Fields,
  family: ToolFamily | undefined,
): string {
  if (canonical === "call_mcp_tool") {
    const proxy = mcpProxyLabel(fields);
    if (proxy !== undefined) {
      return proxy;
    }
  }
  const detail = text(fields, "toolSummary")
    ?? antigravityCommandOf(fields)
    ?? antigravityPathOf(fields)
    ?? text(fields, "query")
    ?? text(fields, "Recipient");
  if (detail === undefined) {
    return firstLine(name);
  }
  return family === undefined || nativeFamily(canonical) === undefined
    ? `${firstLine(name)}: ${firstLine(detail)}`
    : firstLine(detail);
}

function mcpProxy(
  fields: Fields,
): { readonly server: string | undefined; readonly tool: string | undefined } {
  return { server: text(fields, "ServerName"), tool: text(fields, "ToolName") };
}

function mcpProxyLabel(fields: Fields): string | undefined {
  const { server, tool } = mcpProxy(fields);
  if (tool === undefined) {
    return undefined;
  }
  return server === undefined ? firstLine(tool) : `${server}: ${firstLine(tool)}`;
}

function nativeFamily(canonical: string): ToolFamily | undefined {
  switch (canonical) {
    case "run_command": { return "command"; }
    case "read_file": { return "read"; }
    case "edit_file":
    case "write_file": { return "edit"; }
    case "search_web": { return "web"; }
    default: { return undefined; }
  }
}

function nativeLabel(
  call: ToolCallPayload,
  fields: Fields,
  ctx: { readonly canonical: string; readonly family: ToolFamily; readonly fallback: string },
): string {
  const summary = text(fields, "toolSummary")
    ?? (ctx.canonical === "run_command" ? antigravityCommandOf(fields) : undefined)
    ?? (ctx.canonical === "search_web" ? text(fields, "query") : undefined)
    ?? antigravityPathOf(fields);
  if (call.title !== null && call.title !== undefined && call.title !== "") {
    const title = firstLine(call.title);
    const cleaned = ctx.family === "command" ? title : title.replace(/^Run\s+/u, "");
    if (canonicalToolName(cleaned) !== ctx.canonical || summary === undefined) {
      return cleaned;
    }
  }
  return summary === undefined ? ctx.fallback : firstLine(summary);
}

function mapMcpProxy(fields: Fields, payload: ToolBody["payload"]): ToolBody {
  const { server: rawServer, tool } = mcpProxy(fields);
  const server = rawServer ?? payload.server;
  let label = payload.label;
  if (tool !== undefined) {
    label = server === null ? firstLine(tool) : `${server}: ${firstLine(tool)}`;
  }
  return {
    kind: "tool",
    payload: { ...payload, family: "mcp", server, label },
  };
}

function mapPlanHandoff(
  spec: {
    readonly rawName: string;
    readonly canonical: string;
    readonly fields: Fields;
    readonly input: ToolBody["payload"]["input"];
  },
  prev: ToolBody["payload"] | undefined,
): ToolBody {
  const input = spec.input ?? prev?.input ?? null;
  if (spec.canonical === "exit_plan_mode") {
    const plan = text(spec.fields, "plan");
    const heading = plan === undefined ? undefined : markdownHeading(plan);
    const label = heading === undefined
      ? "Handed plan to executor"
      : `Handed plan to executor · ${firstLine(heading)}`;
    const output = plan === undefined || plan.trim() === "" ? (prev?.output ?? null) : tail(plan);
    return handoffBody(spec.rawName, { label, input, output });
  }
  const reason = text(spec.fields, "reason");
  const output = reason === undefined || reason.trim() === ""
    ? (prev?.output ?? null)
    : tail(reason);
  return handoffBody(spec.rawName, { label: "Returned to planner for review", input, output });
}

function handoffBody(
  name: string,
  fields: {
    readonly label: string;
    readonly input: ToolBody["payload"]["input"];
    readonly output: string | null;
  },
): ToolBody {
  return {
    kind: "tool",
    payload: {
      name,
      family: "agent",
      label: fields.label,
      input: fields.input,
      output: fields.output,
      exitCode: null,
      patch: null,
      files: [],
      server: null,
      images: [],
    },
  };
}
