import type { Item } from "../../protocol/model";
import type { ToolCallPayload } from "../acp/schema";
import { fieldsOf, firstLine, text } from "../shared/bounds";
import {
  type AgentRegistry,
  extractConversationId,
  isTerminalStatus,
  outcomeOf,
  outputText,
  subagentStartFrom,
  type TrackedAgent,
} from "./agents";
import type { SubagentReconciler } from "./subagent-files";

/** Narrow context passed from `AntigravityObserver` to tool-call handlers. */
export interface ToolHandlerContext {
  readonly registry: AgentRegistry;
  readonly workflows: Set<string>;
  readonly reconciler: SubagentReconciler;
  readonly attach: (agent: TrackedAgent, conversationId: string, finishOnIdle: boolean) => void;
  readonly pollSubagents: () => void;
  readonly emitBackground: () => void;
}

/** Handles `invoke_subagent`, deferring completion until transcript or descriptor finishes. */
export function handleInvokeSubagent(
  ctx: ToolHandlerContext,
  call: ToolCallPayload,
  status: Item["status"],
): void {
  const key = call.toolCallId;
  const fields = fieldsOf(call.rawInput);
  const start = subagentStartFrom(call);
  const agent = ctx.registry.get(key) ?? ctx.registry.spawn(key, {
    kind: "subagent",
    subagent: start,
    expected: { role: text(fields, "Role") ?? null, typeName: start.agentType },
  });
  const conversationId = extractConversationId(call);
  if (conversationId !== null && agent.conversationId === null) {
    ctx.reconciler.claim(conversationId);
    ctx.attach(agent, conversationId, true);
  } else if (agent.conversationId === null) {
    const unclaimed = ctx.reconciler.takeMatching(agent);
    if (unclaimed === undefined) {
      ctx.pollSubagents();
    } else {
      ctx.attach(agent, unclaimed.conversationId, true);
    }
  }
  if (status === "failed" || status === "declined" || status === "interrupted") {
    ctx.registry.finish(agent, outcomeOf(status), outputText(call));
  }
}

/** Handles `manage_subagents` kill actions against active tracked agents. */
export function handleManageSubagents(
  ctx: ToolHandlerContext,
  call: ToolCallPayload,
  status: Item["status"],
): void {
  if (status !== "completed") {
    return;
  }
  const fields = fieldsOf(call.rawInput);
  const action = text(fields, "Action");
  if (action === "kill_all") {
    for (const agent of ctx.registry.values()) {
      if (agent.kind === "subagent" && agent.running) {
        ctx.registry.finish(agent, "interrupted", agent.tailer?.summary ?? null);
      }
    }
    return;
  }
  if (action === "kill" && Array.isArray(fields["ConversationIds"])) {
    for (const entry of fields["ConversationIds"]) {
      const target = typeof entry === "string" ? ctx.registry.byConversation(entry) : undefined;
      if (target?.running === true) {
        ctx.registry.finish(target, "interrupted", target.tailer?.summary ?? null);
      }
    }
  }
}

/** Handles `send_message`, reviving idle tracked or preexisting subagents when messaged. */
export function handleSendMessage(ctx: ToolHandlerContext, call: ToolCallPayload): void {
  const fields = fieldsOf(call.rawInput);
  const recipient = text(fields, "Recipient");
  const message = text(fields, "Message") ?? "";
  if (recipient === undefined) {
    return;
  }
  const target = ctx.registry.byConversation(recipient);
  if (target === undefined) {
    const old = ctx.reconciler.takePreexisting(recipient);
    if (old !== undefined) {
      const revived = ctx.registry.spawn(`sub:${recipient}`, {
        kind: "subagent",
        subagent: {
          description: firstLine(old.role ?? old.typeName ?? recipient),
          agentType: old.typeName,
          prompt: message,
          model: null,
          effort: null,
        },
      });
      ctx.attach(revived, recipient, true);
    }
    return;
  }
  if (target.running) {
    return;
  }
  ctx.registry.revive(target, {
    description: target.expectedRole ?? target.key,
    agentType: target.expectedType ?? target.kind,
    prompt: message,
    model: target.lastModel,
    effort: null,
  });
  if (target.conversationId !== null) {
    ctx.attach(target, target.conversationId, target.kind === "subagent");
  }
}

/** Handles `run_workflow` lifecycle and background task counting. */
export function handleWorkflow(
  ctx: ToolHandlerContext,
  call: ToolCallPayload,
  status: Item["status"],
): void {
  const key = call.toolCallId;
  const fields = fieldsOf(call.rawInput);
  let agent = ctx.registry.get(key);
  if (agent === undefined) {
    const description = text(fields, "Description") ?? text(fields, "ScriptPath") ?? "Workflow";
    agent = ctx.registry.spawn(key, {
      kind: "workflow",
      subagent: {
        description: firstLine(description),
        agentType: "workflow",
        prompt: text(fields, "Description") ?? "",
        model: null,
        effort: null,
      },
    });
    ctx.workflows.add(key);
    ctx.emitBackground();
  }
  if (isTerminalStatus(status)) {
    ctx.workflows.delete(key);
    ctx.emitBackground();
    ctx.registry.finish(agent, outcomeOf(status), outputText(call));
  }
}
