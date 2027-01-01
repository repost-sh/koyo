import type {
  Mode,
  Question,
  RequestPayload,
  Response,
  ToolFamily,
} from "../../protocol/model";
import type { SessionSink } from "../provider";
import { approvalTitle, firstLine, head, type ToolBody } from "../shared/bounds";
import { koyoToolRunsUnasked } from "../shared/prompts";
import { previewChange } from "./diff";
import { answerElicitation, type ElicitationParser } from "./elicitation";
import type { CustomRequestContext } from "./hooks";
import {
  diffEntries,
  isKoyoMcpServer,
  type MappedTool,
  mapToolCall,
  mcpTarget,
} from "./mapping";

export { answerElicitation } from "./elicitation";
import { METHOD_NOT_FOUND, RpcError } from "./rpc";
import {
  ElicitParams,
  type PermissionOption,
  RequestPermissionParams,
  type ToolCallPayload,
} from "./schema";

/** ACP v1 response shape for `session/request_permission`. */
export type PermissionOutcome =
  | { readonly outcome: { readonly outcome: "selected"; readonly optionId: string } }
  | { readonly outcome: { readonly outcome: "cancelled" } };

const CANCELLED: PermissionOutcome = { outcome: { outcome: "cancelled" } };

/** Live context used to evaluate an inbound ACP `session/request_permission` call. */
export interface PermissionContext {
  readonly mode: Mode | null;
  readonly cwd?: string | undefined;
  readonly sessionId?: string | undefined;
  /** True when the ACP agent itself is running in its native `auto` permission mode. */
  readonly nativeAutoActive: boolean;
  readonly sink: SessionSink;
  readonly signal: AbortSignal;
  /** Vendor predicate identifying interactive questions sent over `request_permission`. */
  readonly isInteraction?: ((toolCall: ToolCallPayload) => boolean) | undefined;
  /** Vendor extractor returning Koyo's MCP tool name when `toolCall` targets Koyo's server. */
  readonly koyoTool?: ((toolCall: ToolCallPayload, name: string) => string | undefined) | undefined;
  /** Vendor parser for non-standard ACP `elicitation/create` schemas. */
  readonly parseElicitation?: ElicitationParser | undefined;
  /** Vendor handler for provider-specific inbound reverse-requests. */
  readonly onCustomRequest?: ((
    method: string,
    params: unknown,
    context: CustomRequestContext,
  ) => Promise<unknown>) | undefined;
  /** Vendor extractor for security warning text attached to an option's `_meta`. */
  readonly optionWarning?: ((option: PermissionOption) => string | null) | undefined;
  /** Vendor hook normalizing tool calls into Koyo `ToolBody` payloads for timeline and prompts. */
  readonly mapTool?:
    | ((call: ToolCallPayload, mapped: MappedTool, previous?: ToolBody) => MappedTool)
    | undefined;
  readonly onDeclined: (toolCallId: string) => void;
  readonly onCancel: () => void;
}

/** Dispatches an inbound ACP client request (`session/request_permission`, elicitation). */
export async function handleAcpRequest(
  method: string,
  params: unknown,
  context: PermissionContext,
): Promise<unknown> {
  if (method === "session/request_permission") {
    const parsed = RequestPermissionParams.safeParse(params);
    return parsed.success ? await answerPermission(parsed.data, context) : CANCELLED;
  }
  if (method === "elicitation/create" || method === "session/elicit") {
    const parsed = ElicitParams.safeParse(params);
    return parsed.success
      ? await answerElicitation(
          parsed.data,
          context.sink,
          context.signal,
          context.parseElicitation,
        )
      : { action: "cancel" };
  }
  if (context.onCustomRequest !== undefined) {
    return await context.onCustomRequest(method, params, {
      cwd: context.cwd ?? "",
      sink: context.sink,
      signal: context.signal,
      parseElicitation: context.parseElicitation,
    });
  }
  throw new RpcError(METHOD_NOT_FOUND, `Unsupported ACP client method: ${method}`);
}

/**
 * Evaluates an inbound ACP `session/request_permission` request against Koyo's live permission
 * mode, the rule for Koyo's own tools under it, and vendor interactive questions.
 */
export async function answerPermission(
  params: RequestPermissionParams,
  context: PermissionContext,
): Promise<PermissionOutcome> {
  const { toolCall, options } = params;
  if (context.isInteraction?.(toolCall) === true) {
    return await answerInteraction(toolCall, options, context);
  }
  if (context.mode === "full_access") {
    return selectOption(pickOption(options, ["allow_once", "allow_always"]));
  }
  const base = mapToolCall(toolCall);
  const mapped = context.mapTool === undefined ? base : context.mapTool(toolCall, base);
  const { payload: tool } = mapped.body;
  if (shouldAutoAllow({
    mode: context.mode,
    nativeAutoActive: context.nativeAutoActive,
    family: tool.family,
    name: tool.name,
    toolCall,
    koyoTool: context.koyoTool,
  })) {
    return selectOption(pickOption(options, ["allow_once", "allow_always"]));
  }
  const payload = approvalPayload(toolCall, mapped, options, context);
  const bySubagent = context.sessionId !== undefined && params.sessionId !== context.sessionId;
  const response = await safeAsk(context.sink, payload, context.signal, bySubagent);
  return translateDecision(response, options, toolCall.toolCallId, context);
}

/** Whether a tool call is one of Koyo's own that runs without asking in `mode`. */
function isKoyoToolUnasked(check: {
  readonly name: string;
  readonly toolCall: ToolCallPayload;
  readonly mode: Mode | null;
  readonly koyoTool?: ((toolCall: ToolCallPayload, name: string) => string | undefined) | undefined;
}): boolean {
  const custom = check.koyoTool?.(check.toolCall, check.name);
  if (custom !== undefined) {
    return koyoToolRunsUnasked(custom, check.mode);
  }
  const target = mcpTarget(check.toolCall, check.name);
  return target !== undefined
    && isKoyoMcpServer(target.server)
    && koyoToolRunsUnasked(target.tool, check.mode);
}

function shouldAutoAllow(check: {
  readonly mode: Mode | null;
  readonly nativeAutoActive: boolean;
  readonly family: ToolFamily;
  readonly name: string;
  readonly toolCall: ToolCallPayload;
  readonly koyoTool?: ((toolCall: ToolCallPayload, name: string) => string | undefined) | undefined;
}): boolean {
  const { mode, nativeAutoActive, family, name, toolCall, koyoTool } = check;
  if (isKoyoToolUnasked({ name, toolCall, mode, koyoTool })) {
    return true;
  }
  switch (mode) {
    case "full_access": {
      return true;
    }
    case "accept_edits": {
      return family === "edit" || family === "read" || family === "search";
    }
    case "auto": {
      return !nativeAutoActive && (family === "edit" || family === "read" || family === "search");
    }
    case "ask":
    case null: {
      return false;
    }
  }
}

async function answerInteraction(
  toolCall: ToolCallPayload,
  options: readonly PermissionOption[],
  context: PermissionContext,
): Promise<PermissionOutcome> {
  const questionText = toolCall.title ?? "Choose an option";
  const question: Question = {
    id: toolCall.toolCallId,
    header: "Question",
    question: questionText,
    multiSelect: false,
    options: options.map((option) => ({
      label: option.name,
      description: context.optionWarning?.(option) ?? null,
      preview: null,
    })),
  };
  const payload: RequestPayload = { kind: "question", questions: [question], live: true };
  const response = await safeAsk(context.sink, payload, context.signal);
  if (response?.kind !== "question") {
    return CANCELLED;
  }
  const chosen = response.answers[question.id]?.[0];
  return chosen === undefined
    ? CANCELLED
    : selectOption(options.find((option) => option.name === chosen));
}

function approvalPayload(
  toolCall: ToolCallPayload,
  mapped: MappedTool,
  options: readonly PermissionOption[],
  context: PermissionContext,
): RequestPayload {
  const { payload: tool } = mapped.body;
  const kept = tool.input ?? {};
  const diff = diffEntries(toolCall.content)[0];
  const allowAlways = pickOption(options, ["allow_always"]);
  const warning = allowAlways === undefined
    ? null
    : (context.optionWarning?.(allowAlways) ?? null);
  return {
    kind: "approval",
    tool: tool.name,
    family: tool.family,
    title: approvalTitle(tool.family, tool.name),
    label: firstLine(toolCall.title ?? diff?.path ?? tool.label),
    detail: approvalDetail(tool, mapped.command, diff?.path, kept),
    change: diff === undefined ? null : previewChange(diff.oldText, diff.newText),
    input: kept,
    reason: warning,
    allowSession: allowAlways === undefined ? null : { label: allowAlways.name },
  };
}

function translateDecision(
  response: Response | null,
  options: readonly PermissionOption[],
  toolCallId: string,
  context: PermissionContext,
): PermissionOutcome {
  if (response?.kind !== "approval") {
    if (!context.signal.aborted) {
      context.onDeclined(toolCallId);
    }
    return CANCELLED;
  }
  switch (response.decision) {
    case "allow": {
      return selectOption(pickOption(options, ["allow_once", "allow_always"]));
    }
    case "allow_session": {
      return selectOption(pickOption(options, ["allow_always", "allow_once"]));
    }
    case "deny": {
      context.onDeclined(toolCallId);
      return selectOption(pickOption(options, ["reject_once", "reject_always"]));
    }
    case "cancel": {
      context.onDeclined(toolCallId);
      context.onCancel();
      return CANCELLED;
    }
  }
}

function approvalDetail(
  tool: ToolBody["payload"],
  command: string | undefined,
  diffPath: string | undefined,
  kept: unknown,
): string {
  if (tool.family === "command") {
    if (command !== undefined) {
      return head(command);
    }
    if (tool.label !== tool.name) {
      return head(tool.label);
    }
  }
  if (diffPath !== undefined) {
    return diffPath;
  }
  const path = tool.files[0];
  return (tool.family === "read" || tool.family === "edit") && path !== undefined
    ? path
    : head(JSON.stringify(kept, null, 2));
}

function pickOption(
  options: readonly PermissionOption[],
  kinds: readonly string[],
): PermissionOption | undefined {
  for (const kind of kinds) {
    const found = options.find((option) => option.kind === kind);
    if (found !== undefined) {
      return found;
    }
  }
  return undefined;
}

function selectOption(option: PermissionOption | undefined): PermissionOutcome {
  return option === undefined
    ? CANCELLED
    : { outcome: { outcome: "selected", optionId: option.optionId } };
}

/** Prompts the person on `sink`, returning `null` if the request aborts or fails. */
export async function safeAsk(
  sink: SessionSink,
  payload: RequestPayload,
  signal: AbortSignal,
  bySubagent = false,
): Promise<Response | null> {
  try {
    return await sink.ask(payload, signal, bySubagent);
  } catch {
    return null;
  }
}
