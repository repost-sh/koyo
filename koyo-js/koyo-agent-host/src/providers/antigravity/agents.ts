import type { Item } from "../../protocol/model";
import { blockText } from "../acp/mapping";
import type { ToolCallPayload } from "../acp/schema";
import type { Outcome, SessionSink, SubagentStart } from "../provider";
import { fieldsOf, firstLine, head, text } from "../shared/bounds";
import type { TranscriptTailer } from "./transcript";

const UUID_PATTERN = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/iu;
const SUMMARY_BOUND = 4 * 1024;

export type AgentKind = "subagent" | "workflow" | "swarm";

/** Spawn specification registered on `AgentRegistry`. */
export interface SpawnSpec {
  readonly kind: AgentKind;
  readonly subagent: SubagentStart;
  readonly parentKey?: string | null;
  readonly expected?: { readonly role: string | null; readonly typeName: string | null };
}

/** Mutable state tracked for one Antigravity subagent, workflow, or swarm worker. */
export class TrackedAgent {
  readonly key: string;
  readonly kind: AgentKind;
  readonly expectedRole: string | null;
  readonly expectedType: string | null;
  conversationId: string | null = null;
  running = true;
  tailer: TranscriptTailer | null = null;
  lastModel: string | null;
  lastProgress: string | null = null;

  constructor(
    key: string,
    kind: AgentKind,
    model: string | null,
    expected?: { readonly role: string | null; readonly typeName: string | null },
  ) {
    this.key = key;
    this.kind = kind;
    this.lastModel = model;
    this.expectedRole = expected?.role ?? null;
    this.expectedType = expected?.typeName ?? null;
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

  markIdle(): {
    readonly summary: string | null;
    readonly usage: TranscriptTailer["usage"] | null;
  } {
    this.running = false;
    return { summary: this.tailer?.summary ?? null, usage: this.tailer?.usage ?? null };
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

/**
 * Shared registry owning tracked Antigravity subagents, workflows, swarm workers, conversation
 * lookups, and lifecycle event emission.
 */
export class AgentRegistry {
  readonly #sink: SessionSink;
  readonly #agents = new Map<string, TrackedAgent>();
  readonly #byConversation = new Map<string, TrackedAgent>();
  readonly #swarmConversations = new Set<string>();

  constructor(sink: SessionSink) {
    this.#sink = sink;
  }

  get(key: string): TrackedAgent | undefined {
    return this.#agents.get(key);
  }

  byConversation(conversationId: string): TrackedAgent | undefined {
    return this.#byConversation.get(conversationId);
  }

  values(): IterableIterator<TrackedAgent> {
    return this.#agents.values();
  }

  trackConversation(conversationId: string, agent: TrackedAgent): void {
    this.#byConversation.set(conversationId, agent);
  }

  noteSwarm(conversationId: string): void {
    this.#swarmConversations.add(conversationId);
  }

  isSwarm(conversationId: string): boolean {
    return this.#swarmConversations.has(conversationId);
  }

  spawn(key: string, spec: SpawnSpec): TrackedAgent {
    const agent = new TrackedAgent(key, spec.kind, spec.subagent.model, spec.expected);
    this.#agents.set(key, agent);
    this.#sink.event({
      type: "subagent.started",
      key,
      parentKey: spec.parentKey ?? null,
      subagent: spec.subagent,
    });
    return agent;
  }

  revive(agent: TrackedAgent, subagent: SubagentStart): void {
    agent.revive();
    this.#sink.event({
      type: "subagent.started",
      key: agent.key,
      parentKey: null,
      subagent,
    });
  }

  idle(agent: TrackedAgent, rawSummary: string | null): void {
    if (!agent.running) {
      return;
    }
    const { summary: tailSummary, usage } = agent.markIdle();
    this.emitEnded(agent, "completed", rawSummary ?? tailSummary, usage);
  }

  finish(agent: TrackedAgent, outcome: Outcome, rawSummary: string | null): void {
    if (!agent.running) {
      return;
    }
    const { summary: tailSummary, usage } = agent.stop();
    this.emitEnded(agent, outcome, rawSummary ?? tailSummary, usage);
  }

  emitEnded(
    agent: TrackedAgent,
    outcome: Outcome,
    rawSummary: string | null,
    usage: TranscriptTailer["usage"] | null,
  ): void {
    const summary = rawSummary === null || rawSummary.trim() === ""
      ? null
      : head(rawSummary.trim(), SUMMARY_BOUND);
    this.#sink.event({
      type: "subagent.ended",
      key: agent.key,
      outcome,
      summary,
      usage: usage !== null && (usage.tokens > 0 || usage.tools > 0) ? usage : null,
    });
  }

  clear(): void {
    for (const agent of this.#agents.values()) {
      agent.stop();
    }
    this.#agents.clear();
    this.#byConversation.clear();
    this.#swarmConversations.clear();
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
