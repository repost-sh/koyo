import { z } from "zod";

import { log } from "../../log";
import type { Mode, Question, RequestPayload } from "../../protocol/model";
import { answerElicitation } from "../acp/elicitation";
import { HANDSHAKE_MS } from "../acp/handshake";
import type { CustomRequestContext, SyncedMode } from "../acp/hooks";
import { blockText } from "../acp/mapping";
import { safeAsk } from "../acp/permissions";
import { type AcpRpc, METHOD_NOT_FOUND, RpcError } from "../acp/rpc";
import { type ContentBlock, ElicitParams } from "../acp/schema";
import type { PromptWire } from "../acp/turn";
import { head } from "../shared/bounds";

const EmptyResult = z.unknown();

const ForkResult = z.object({
  newSessionId: z.string().min(1),
}).loose();

const GrokQuestionOption = z.object({
  label: z.string(),
  description: z.string().nullish(),
  preview: z.string().nullish(),
}).loose();

const GrokQuestionItem = z.object({
  id: z.string().optional(),
  header: z.string().nullish(),
  question: z.string(),
  multiSelect: z.boolean().optional(),
  options: z.array(GrokQuestionOption).optional(),
}).loose();

const AskUserQuestionParams = z.object({
  toolCallId: z.string().optional(),
  questions: z.array(GrokQuestionItem),
}).loose();

const ExitPlanModeParams = z.object({
  toolCallId: z.string().optional(),
  planContent: z.string().nullish(),
}).loose();

const McpElicitParams = z.object({
  elicitationId: z.string().optional(),
  serverName: z.string().optional(),
  message: z.string().optional(),
  requestedSchema: ElicitParams.shape.requestedSchema,
}).loose();

const FolderTrustParams = z.object({
  folder: z.string().optional(),
  cwd: z.string().optional(),
  path: z.string().optional(),
}).loose();

/** Selects model and optional context window on a live Grok ACP session via `session/set_model`. */
export async function setGrokModel(
  rpc: AcpRpc,
  sessionId: string,
  model: { readonly modelId: string; readonly contextWindow: number | null },
): Promise<void> {
  await rpc.request(
    "session/set_model",
    {
      sessionId,
      modelId: model.modelId,
      ...(model.contextWindow === null ? {} : { _meta: { contextWindow: model.contextWindow } }),
    },
    EmptyResult,
    HANDSHAKE_MS,
  );
}

/**
 * Synchronizes Koyo's permission mode and plan mode onto a live Grok ACP session:
 * `_x.ai/yolo_mode_changed` overrides `~/.grok/config.toml`'s permission mode, and
 * `session/set_mode` switches between `"plan"` and `"default"`.
 */
export async function syncGrokMode(
  rpc: AcpRpc,
  sessionId: string,
  desired: { readonly permission: Mode | null; readonly plan: boolean },
): Promise<SyncedMode> {
  const yolo = desired.permission === "full_access";
  const auto = desired.permission === "auto";
  rpc.notify("_x.ai/yolo_mode_changed", { yolo_mode: yolo, auto_mode: auto });
  const modeId = desired.plan ? "plan" : "default";
  try {
    await rpc.request("session/set_mode", { sessionId, modeId }, EmptyResult, HANDSHAKE_MS);
  } catch (error) {
    log.debug(`Grok session/set_mode(${modeId}) failed`, error);
  }
  return { currentModeId: modeId, nativeAuto: auto };
}

/** Forks a Grok session via `_x.ai/session/fork`, returning the new session id. */
export async function forkGrokSession(
  rpc: AcpRpc,
  target: { readonly sessionId: string; readonly cwd: string },
): Promise<string> {
  const result = await rpc.request(
    "_x.ai/session/fork",
    { sourceSessionId: target.sessionId, sourceCwd: target.cwd, newCwd: target.cwd },
    ForkResult,
    HANDSHAKE_MS,
  );
  return result.newSessionId;
}

/** Steers a running Grok turn via `_x.ai/interject`. */
export async function steerGrokTurn(
  wire: PromptWire,
  blocks: readonly ContentBlock[],
): Promise<void> {
  const text = blocks.map(blockText).filter((piece) => piece !== "").join("\n").trim();
  if (text === "") {
    return;
  }
  await wire.rpc.request(
    "_x.ai/interject",
    { sessionId: wire.sessionId, text },
    EmptyResult,
    HANDSHAKE_MS,
  );
}

/** Handles Grok-specific inbound ACP reverse-requests from `grok agent stdio`. */
export async function handleGrokRequest(
  method: string,
  params: unknown,
  context: CustomRequestContext,
): Promise<unknown> {
  switch (method) {
    case "_x.ai/ask_user_question":
    case "x.ai/ask_user_question": {
      return await answerGrokQuestion(params, context);
    }
    case "_x.ai/exit_plan_mode":
    case "x.ai/exit_plan_mode": {
      return await answerGrokExitPlan(params, context);
    }
    case "_x.ai/mcp/elicit":
    case "x.ai/mcp/elicit": {
      return await answerGrokElicit(params, context);
    }
    case "_x.ai/folder_trust/request":
    case "x.ai/folder_trust/request": {
      return await answerGrokFolderTrust(params, context);
    }
    default: {
      throw new RpcError(METHOD_NOT_FOUND, `Unsupported Grok ACP client method: ${method}`);
    }
  }
}

async function answerGrokQuestion(
  params: unknown,
  context: CustomRequestContext,
): Promise<unknown> {
  const parsed = AskUserQuestionParams.safeParse(params);
  if (!parsed.success || parsed.data.questions.length === 0) {
    return { outcome: "cancelled" };
  }
  const questions: Question[] = parsed.data.questions.map((item, index) => ({
    id: item.id ?? `q${String(index + 1)}`,
    header: item.header ?? (parsed.data.questions.length === 1
      ? "Question"
      : `Question ${String(index + 1)}`),
    question: item.question,
    multiSelect: item.multiSelect === true,
    options: (item.options ?? []).map((opt) => ({
      label: opt.label,
      description: opt.description ?? null,
      preview: opt.preview ?? null,
    })),
  }));
  const response = await safeAsk(
    context.sink,
    { kind: "question", questions, live: true },
    context.signal,
  );
  if (response?.kind !== "question") {
    return { outcome: "cancelled" };
  }
  const answers: Record<string, string | string[]> = {};
  for (const question of questions) {
    const picked = (response.answers[question.id] ?? [])
      .map((entry) => entry.trim())
      .filter((entry) => entry !== "");
    if (picked.length > 0) {
      answers[question.question] = question.multiSelect ? picked : (picked[0] ?? "");
    }
  }
  return Object.keys(answers).length === 0
    ? { outcome: "cancelled" }
    : { outcome: "accepted", answers };
}

async function answerGrokExitPlan(
  params: unknown,
  context: CustomRequestContext,
): Promise<unknown> {
  const parsed = ExitPlanModeParams.safeParse(params);
  const plan = parsed.success ? (parsed.data.planContent ?? "") : "";
  const payload: RequestPayload = {
    kind: "approval",
    tool: "exit_plan_mode",
    family: "agent",
    title: "Approve plan",
    label: "Review and approve plan",
    detail: plan === "" ? "Proceed with implementing the plan?" : head(plan),
    change: null,
    input: plan === "" ? {} : { plan },
    reason: null,
    allowSession: null,
  };
  const response = await safeAsk(context.sink, payload, context.signal);
  if (response?.kind !== "approval") {
    return { approved: false, outcome: "cancelled" };
  }
  const approved = response.decision === "allow" || response.decision === "allow_session";
  return {
    approved,
    outcome: approved ? "approved" : "rejected",
    ...(response.message === null ? {} : { feedback: response.message }),
  };
}

async function answerGrokElicit(
  params: unknown,
  context: CustomRequestContext,
): Promise<unknown> {
  const parsed = McpElicitParams.safeParse(params);
  if (!parsed.success) {
    return { action: "cancel" };
  }
  const prefix = parsed.data.serverName === undefined ? "" : `${parsed.data.serverName}: `;
  const message = `${prefix}${parsed.data.message ?? "Provide input"}`;
  return await answerElicitation(
    { message, requestedSchema: parsed.data.requestedSchema },
    context.sink,
    context.signal,
    context.parseElicitation,
  );
}

async function answerGrokFolderTrust(
  params: unknown,
  context: CustomRequestContext,
): Promise<unknown> {
  const parsed = FolderTrustParams.safeParse(params);
  const folder = parsed.success
    ? (parsed.data.folder ?? parsed.data.cwd ?? parsed.data.path ?? context.cwd)
    : context.cwd;
  if (folder !== "" && folder === context.cwd) {
    return { trusted: true, outcome: "trusted" };
  }
  const payload: RequestPayload = {
    kind: "approval",
    tool: "folder_trust",
    family: "other",
    title: "Trust folder",
    label: folder === "" ? "Trust workspace folder" : folder,
    detail: folder === "" ? "Allow SpaceXSI to load project hooks and config?" : folder,
    change: null,
    input: { folder },
    reason: null,
    allowSession: null,
  };
  const response = await safeAsk(context.sink, payload, context.signal);
  const trusted = response?.kind === "approval"
    && (response.decision === "allow" || response.decision === "allow_session");
  return { trusted, outcome: trusted ? "trusted" : "denied" };
}
