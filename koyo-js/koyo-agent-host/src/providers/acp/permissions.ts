import type {
  Mode,
  Question,
  RequestPayload,
  Response,
  ToolFamily,
} from "../../protocol/model";
import type { SessionSink } from "../provider";
import { approvalTitle, bounded, fieldsOf, firstLine, head } from "../shared/bounds";
import { KOYO_READ_SET } from "../shared/prompts";
import { previewChange } from "./diff";
import {
  commandOf,
  diffEntries,
  filePathOf,
  mcpTarget,
  toolFamily,
  toolNameOf,
} from "./mapping";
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
  /** True when the ACP agent itself is running in its native `auto` permission mode. */
  readonly nativeAutoActive: boolean;
  readonly sink: SessionSink;
  readonly signal: AbortSignal;
  /** Vendor predicate identifying interactive questions sent over `request_permission`. */
  readonly isInteraction?: ((toolCall: ToolCallPayload) => boolean) | undefined;
  /** Vendor extractor for security warning text attached to an option's `_meta`. */
  readonly optionWarning?: ((option: PermissionOption) => string | null) | undefined;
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
      ? await answerElicitation(parsed.data, context.sink, context.signal)
      : { action: "cancel" };
  }
  throw new RpcError(METHOD_NOT_FOUND, `Unsupported ACP client method: ${method}`);
}

/**
 * Evaluates an inbound ACP `session/request_permission` request against Koyo's live permission
 * mode, Koyo's read-only MCP tool allow-list, and vendor interactive questions.
 */
export async function answerPermission(
  params: RequestPermissionParams,
  context: PermissionContext,
): Promise<PermissionOutcome> {
  const { toolCall, options } = params;
  if (context.isInteraction?.(toolCall) === true) {
    return await answerInteraction(toolCall, options, context);
  }
  const name = toolNameOf(toolCall) ?? "Tool";
  const family = toolFamily(toolCall.kind, name, toolCall);
  if (shouldAutoAllow({
    mode: context.mode,
    nativeAutoActive: context.nativeAutoActive,
    family,
    name,
    toolCall,
  })) {
    return selectOption(pickOption(options, ["allow_once", "allow_always"]));
  }
  const payload = approvalPayload(toolCall, name, family, {
    options,
    optionWarning: context.optionWarning,
  });
  const response = await safeAsk(context.sink, payload, context.signal);
  return translateDecision(response, options, toolCall.toolCallId, context);
}

/** Whether a tool call targets one of Koyo's read-only MCP tools. */
export function isKoyoReadTool(name: string, toolCall: ToolCallPayload): boolean {
  const target = mcpTarget(toolCall, name);
  return target?.server === "koyo" && KOYO_READ_SET.has(target.tool);
}

function shouldAutoAllow(check: {
  readonly mode: Mode | null;
  readonly nativeAutoActive: boolean;
  readonly family: ToolFamily;
  readonly name: string;
  readonly toolCall: ToolCallPayload;
}): boolean {
  const { mode, nativeAutoActive, family, name, toolCall } = check;
  if (isKoyoReadTool(name, toolCall)) {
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
  name: string,
  family: ToolFamily,
  extras: {
    readonly options: readonly PermissionOption[];
    readonly optionWarning?: ((option: PermissionOption) => string | null) | undefined;
  },
): RequestPayload {
  const kept = bounded(toolCall.rawInput ?? {});
  const fields = fieldsOf(toolCall.rawInput);
  const diff = diffEntries(toolCall.content)[0];
  const allowAlways = pickOption(extras.options, ["allow_always"]);
  const warning = allowAlways === undefined ? null : (extras.optionWarning?.(allowAlways) ?? null);
  return {
    kind: "approval",
    tool: name,
    family,
    title: approvalTitle(family, name),
    label: firstLine(toolCall.title ?? diff?.path ?? name),
    detail: approvalDetail(family, fields, diff?.path, kept),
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

/** Handles an inbound ACP elicitation form request by presenting it as a Koyo Question drawer. */
export async function answerElicitation(
  params: ElicitParams,
  sink: SessionSink,
  signal: AbortSignal,
): Promise<{ readonly action: "accept" | "decline" | "cancel"; readonly content?: unknown }> {
  const props = Object.entries(params.requestedSchema?.properties ?? {});
  const questions: Question[] = props.length === 0
    ? [{
        id: "response",
        header: "Input",
        question: params.message,
        multiSelect: false,
        options: [],
      }]
    : props.map(([key, prop]) => ({
        id: key,
        header: prop.title ?? key,
        question: prop.description ?? params.message,
        multiSelect: false,
        options: (prop.enum ?? []).map((value) => ({
          label: value,
          description: null,
          preview: null,
        })),
      }));
  const response = await safeAsk(sink, { kind: "question", questions, live: true }, signal);
  if (response?.kind !== "question") {
    return { action: "cancel" };
  }
  const content: Record<string, string> = {};
  for (const question of questions) {
    const picked = response.answers[question.id]?.join(", ");
    if (picked !== undefined && picked !== "") {
      content[question.id] = picked;
    }
  }
  return Object.keys(content).length === 0 ? { action: "decline" } : { action: "accept", content };
}

function approvalDetail(
  family: ToolFamily,
  fields: Readonly<Record<string, unknown>>,
  diffPath: string | undefined,
  kept: unknown,
): string {
  if (family === "command") {
    const command = commandOf(fields);
    if (command !== undefined) {
      return head(command);
    }
  }
  if (diffPath !== undefined) {
    return diffPath;
  }
  const path = filePathOf(fields);
  return (family === "read" || family === "edit") && path !== undefined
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

async function safeAsk(
  sink: SessionSink,
  payload: RequestPayload,
  signal: AbortSignal,
): Promise<Response | null> {
  try {
    return await sink.ask(payload, signal, false);
  } catch {
    return null;
  }
}
