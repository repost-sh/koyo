import type { Item } from "../../protocol/model";
import { blockText } from "../acp/mapping";
import type { ToolCallPayload } from "../acp/schema";
import type { Outcome, SubagentStart } from "../provider";
import { fieldsOf, firstLine, text } from "../shared/bounds";
import type { TranscriptTailer } from "./transcript";

const UUID_PATTERN = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/iu;

export type AgentKind = "subagent" | "workflow" | "swarm";

/** Mutable state tracked for one Antigravity subagent, workflow, or swarm worker. */
export class TrackedAgent {
  readonly key: string;
  readonly kind: AgentKind;
  conversationId: string | null = null;
  running = true;
  tailer: TranscriptTailer | null = null;
  lastModel: string | null;
  lastProgress: string | null = null;

  constructor(key: string, kind: AgentKind, model: string | null) {
    this.key = key;
    this.kind = kind;
    this.lastModel = model;
  }

  attach(conversationId: string, tailer: TranscriptTailer | null): void {
    this.conversationId = conversationId;
    if (tailer !== null) {
      this.tailer = tailer;
      tailer.start();
    }
  }

  note(model: string | null, progress: string): void {
    if (model !== null) {
      this.lastModel = model;
    }
    this.lastProgress = progress;
  }

  revive(): void {
    this.running = true;
  }

  stop(): { readonly summary: string | null; readonly usage: TranscriptTailer["usage"] | null } {
    this.running = false;
    const summary = this.tailer?.summary ?? null;
    const usage = this.tailer?.usage ?? null;
    this.tailer?.stop();
    this.tailer = null;
    return { summary, usage };
  }
}

export function isTerminalStatus(status: Item["status"]): boolean {
  return status === "completed" || status === "failed"
    || status === "declined" || status === "interrupted";
}

export function outcomeOf(status: Item["status"]): Outcome {
  if (status === "completed") {
    return "completed";
  }
  return status === "failed" ? "failed" : "interrupted";
}

export function canonicalToolName(raw: string | undefined): string {
  if (raw === undefined) {
    return "";
  }
  const stripped = raw.includes(":") ? (raw.split(":").at(-1) ?? raw) : raw;
  return stripped.trim().toLowerCase().replace(/^run\s+/u, "");
}

export function subagentStartFrom(call: ToolCallPayload): SubagentStart {
  const fields = fieldsOf(call.rawInput);
  const role = text(fields, "Role");
  const typeName = text(fields, "TypeName") ?? null;
  const prompt = text(fields, "Prompt") ?? "";
  const rawModel = text(fields, "Model");
  const model = rawModel === undefined || rawModel === "inherit" ? null : rawModel;
  return {
    description: firstLine(role ?? typeName ?? call.title ?? "Subagent"),
    agentType: typeName,
    prompt,
    model,
    effort: null,
  };
}

export function extractConversationId(call: ToolCallPayload): string | null {
  const fields = fieldsOf(call.rawOutput);
  const direct = text(fields, "conversationId") ?? text(fields, "conversation_id");
  if (direct !== undefined) {
    return direct;
  }
  const combined = outputText(call);
  if (combined === null) {
    return null;
  }
  const matched = UUID_PATTERN.exec(combined);
  return matched?.[0] ?? null;
}

export function outputText(call: ToolCallPayload): string | null {
  if (typeof call.rawOutput === "string" && call.rawOutput.trim() !== "") {
    return call.rawOutput;
  }
  const parts: string[] = [];
  for (const entry of call.content ?? []) {
    if (entry.type === "content") {
      const piece = blockText(entry.content);
      if (piece !== "") {
        parts.push(piece);
      }
    }
  }
  return parts.length === 0 ? null : parts.join("\n");
}
