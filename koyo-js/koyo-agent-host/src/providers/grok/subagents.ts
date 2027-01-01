import { z } from "zod";

import { type ChecklistEntry, stepStatusOf } from "../../progress/entries";
import type { Item, SubagentUsage, Usage } from "../../protocol/model";
import type { AcpSessionObserver, ObserverWire } from "../acp/hooks";
import type { AcpRpc } from "../acp/rpc";
import type { SessionUpdate, ToolCallPayload } from "../acp/schema";
import type { Outcome, SessionSink } from "../provider";
import { fieldsOf, firstLine, head } from "../shared/bounds";
import type { Env } from "../shared/environment";
import { grokHomeDir, grokSessionDir } from "./meta";
import { canonicalGrokTool, grokToolName } from "./tools";
import {
  type BackgroundTask,
  GrokSubagentStream,
  mergeSubagentUsage,
  nonEmptyText,
  outcomeFromGrok,
  parseGrokUsage,
  replayGrokJournal,
  type SubagentFinished,
  type SubagentProgress,
  type SubagentSpawned,
  subagentStartFrom,
  SUMMARY_BOUND,
  TodoWriteInput,
  toolOutputText,
  usageFromFinished,
  XaiEnvelope,
  XaiUpdate,
} from "./transcript";

const MAX_BUFFERED_PER_CHILD = 256;
const DEFAULT_CONTEXT_WINDOW = 256_000;
const SUBAGENT_ID_LINE = /subagent_id:\s*([0-9a-f-]{8,})/iu;
const CancelResult = z.unknown();

type BufferedUpdate =
  | { readonly kind: "update"; readonly update: SessionUpdate }
  | { readonly kind: "xai"; readonly params: unknown };

class TrackedSubagent {
  readonly key: string;
  readonly description: string;
  readonly stream: GrokSubagentStream;
  subagentId: string | null = null;
  childSessionId: string | null = null;
  model: string | null;
  running = true;

  constructor(
    key: string,
    description: string,
    model: string | null,
    stream: GrokSubagentStream,
  ) {
    this.key = key;
    this.description = description;
    this.model = model;
    this.stream = stream;
  }

  link(subagentId: string, childSessionId: string): void {
    this.subagentId = subagentId;
    this.childSessionId = childSessionId;
  }

  markStopped(): void {
    this.running = false;
  }
}

/**
 * Observes Grok ACP sessions to project `spawn_subagent`, multiplexed child `session/update`
 * streams, `_x.ai/session_notification` subagent lifecycle, `todo_write` checklists, background
 * tasks, and parent `turn_completed` token/cost usage into Koyo's native driver events.
 */
export class GrokObserver implements AcpSessionObserver {
  readonly #sink: SessionSink;
  readonly #agents = new Map<string, TrackedSubagent>();
  readonly #bySubagentId = new Map<string, TrackedSubagent>();
  readonly #byChildSessionId = new Map<string, TrackedSubagent>();
  readonly #buffered = new Map<string, BufferedUpdate[]>();
  readonly #backgroundTasks = new Set<string>();
  #grokHome: string | null = null;
  #sessionId: string | null = null;
  #cwd: string | null = null;
  #rpc: AcpRpc | null = null;
  #contextWindow = DEFAULT_CONTEXT_WINDOW;
  #turnUsage: Usage | null = null;
  #disposed = false;

  constructor(sink: SessionSink) {
    this.#sink = sink;
  }

  onSession(sessionId: string, env: Env, wire?: ObserverWire): void {
    this.#sessionId = sessionId;
    this.#grokHome = grokHomeDir(env);
    this.#rpc = wire?.rpc ?? null;
    this.#cwd = wire?.cwd ?? null;
  }

  onModel(_model: string | null, contextWindow?: number | null): void {
    if (contextWindow !== undefined) {
      this.#contextWindow = contextWindow ?? DEFAULT_CONTEXT_WINDOW;
    }
  }

  onTool(call: ToolCallPayload, status: Item["status"]): boolean {
    const name = canonicalGrokTool(grokToolName(call));
    if (this.#agents.has(call.toolCallId) || name === "spawn_subagent") {
      this.#handleSpawnTool(call, status);
      return true;
    }
    if (name === "todo_write") {
      this.#syncTodos(call.rawInput);
    }
    return false;
  }

  onChildUpdate(sessionId: string, update: SessionUpdate): void {
    if (this.#disposed || sessionId === this.#sessionId) {
      return;
    }
    const agent = this.#byChildSessionId.get(sessionId);
    if (agent === undefined) {
      this.#bufferChildUpdate(sessionId, { kind: "update", update });
      return;
    }
    if (agent.running) {
      agent.stream.ingestUpdate(update);
    }
  }

  onNotification(method: string, params: unknown): void {
    if (this.#disposed
      || (method !== "_x.ai/session_notification" && method !== "_x.ai/session/update")) {
      return;
    }
    this.#onXaiUpdate(params);
  }

  takeTurnUsage(): Usage | null {
    const usage = this.#turnUsage;
    this.#turnUsage = null;
    return usage;
  }

  stopSubagent(key: string): void {
    const agent = this.#agents.get(key);
    if (agent?.running !== true) {
      return;
    }
    if (this.#rpc !== null && this.#sessionId !== null && agent.subagentId !== null) {
      this.#rpc.request(
        "_x.ai/subagent/cancel",
        { sessionId: this.#sessionId, subagentId: agent.subagentId },
        CancelResult,
      ).catch(() => {});
    }
    const { summary, usage } = agent.stream.finish();
    this.#finishNow(agent, "interrupted", summary, usage);
  }

  dispose(): void {
    this.#disposed = true;
    for (const agent of this.#agents.values()) {
      agent.markStopped();
    }
    this.#agents.clear();
    this.#bySubagentId.clear();
    this.#byChildSessionId.clear();
    this.#buffered.clear();
    if (this.#backgroundTasks.size > 0) {
      this.#backgroundTasks.clear();
      this.#sink.event({ type: "background", tasks: 0 });
    }
  }

  #createTracked(key: string, description: string, model: string | null): TrackedSubagent {
    const stream = new GrokSubagentStream(key, (event) => {
      if (!this.#disposed && this.#agents.get(key)?.running === true) {
        this.#sink.event(event);
      }
    });
    const agent = new TrackedSubagent(key, description, model, stream);
    this.#agents.set(key, agent);
    return agent;
  }

  #handleSpawnTool(call: ToolCallPayload, status: Item["status"]): void {
    const key = call.toolCallId;
    const fields = fieldsOf(call.rawInput);
    let agent = this.#agents.get(key);
    if (agent === undefined) {
      const start = subagentStartFrom(call, fields);
      agent = this.#createTracked(key, start.description, start.model);
      this.#sink.event({ type: "subagent.started", key, parentKey: null, subagent: start });
    }
    const output = toolOutputText(call);
    const extractedId = output === null ? null : (SUBAGENT_ID_LINE.exec(output)?.[1] ?? null);
    if (extractedId !== null && agent.subagentId === null) {
      this.#attachChild(agent, extractedId, extractedId);
    }
    if (status === "failed" || status === "declined" || status === "interrupted") {
      const outcome: Outcome = status === "failed" ? "failed" : "interrupted";
      this.#finishNow(agent, outcome, output, null);
      return;
    }
    if (status === "completed" && agent.subagentId === null) {
      this.#finishNow(agent, "completed", output, null);
    }
  }

  #onXaiUpdate(params: unknown): void {
    const envelope = XaiEnvelope.safeParse(params);
    if (!envelope.success) {
      return;
    }
    const { sessionId, update } = envelope.data;
    if (sessionId !== undefined && this.#sessionId !== null && sessionId !== this.#sessionId) {
      const child = this.#byChildSessionId.get(sessionId);
      if (child === undefined) {
        this.#bufferChildUpdate(sessionId, { kind: "xai", params });
      } else if (child.running) {
        child.stream.ingestXaiUpdate(params);
      }
      return;
    }
    const parsed = XaiUpdate.safeParse(update);
    if (!parsed.success) {
      return;
    }
    this.#dispatchXaiUpdate(parsed.data);
  }

  #dispatchXaiUpdate(update: XaiUpdate): void {
    switch (update.sessionUpdate) {
      case "subagent_spawned": {
        this.#onSubagentSpawned(update);
        return;
      }
      case "subagent_progress": {
        this.#onSubagentProgress(update);
        return;
      }
      case "subagent_finished": {
        this.#onSubagentFinished(update);
        return;
      }
      case "turn_completed": {
        this.#onTurnCompleted(update.usage);
        return;
      }
      case "model_changed": {
        if (update.context_window_selection !== undefined) {
          this.#contextWindow = update.context_window_selection;
        }
        return;
      }
      case "task_backgrounded":
      case "task_completed":
      case "scheduled_task_created":
      case "scheduled_task_deleted": {
        this.#onBackgroundEvent(update);
        break;
      }
    }
  }

  #bufferChildUpdate(childId: string, entry: BufferedUpdate): void {
    const queue = this.#buffered.get(childId) ?? [];
    if (queue.length < MAX_BUFFERED_PER_CHILD) {
      queue.push(entry);
      this.#buffered.set(childId, queue);
    }
  }

  #onSubagentSpawned(update: SubagentSpawned): void {
    const existing = this.#bySubagentId.get(update.subagent_id)
      ?? this.#findUnlinked(update.description ?? undefined);
    const childId = update.child_session_id ?? update.subagent_id;
    const model = update.effective_model_id ?? update.model ?? null;
    if (existing !== undefined) {
      this.#attachChild(existing, update.subagent_id, childId);
      if (model !== null && model !== existing.model) {
        existing.model = model;
        this.#sink.event({ type: "subagent.changed", key: existing.key, change: { model } });
      }
      return;
    }
    const key = `subagent:${update.subagent_id}`;
    const description = firstLine(update.description ?? update.subagent_type ?? "Subagent");
    const agent = this.#createTracked(key, description, model);
    this.#sink.event({
      type: "subagent.started",
      key,
      parentKey: null,
      subagent: {
        description,
        agentType: update.subagent_type ?? null,
        prompt: "",
        model,
        effort: null,
      },
    });
    this.#attachChild(agent, update.subagent_id, childId);
  }

  #onSubagentProgress(update: SubagentProgress): void {
    const agent = this.#bySubagentId.get(update.subagent_id);
    if (agent?.running !== true) {
      return;
    }
    const tokens = Math.max(
      agent.stream.usage.tokens,
      Math.trunc(update.context_window_tokens ?? 0),
    );
    const tools = Math.max(agent.stream.usage.tools, Math.trunc(update.tool_call_count ?? 0));
    if (tokens > 0 || tools > 0) {
      this.#sink.event({
        type: "subagent.changed",
        key: agent.key,
        change: { usage: { tokens, tools } },
      });
    }
  }

  #onSubagentFinished(update: SubagentFinished): void {
    const agent = this.#bySubagentId.get(update.subagent_id)
      ?? this.#agents.get(`subagent:${update.subagent_id}`);
    if (agent?.running !== true) {
      return;
    }
    const outcome = outcomeFromGrok(update.status);
    const reportedUsage = usageFromFinished(update);
    const fallbackText = nonEmptyText(update.output) ?? nonEmptyText(update.error);
    const finalize = (): void => {
      if (!this.#disposed && agent.running) {
        const { summary, usage } = agent.stream.finish();
        this.#finishNow(
          agent,
          outcome,
          fallbackText ?? summary,
          mergeSubagentUsage(reportedUsage, usage),
        );
      }
    };
    if (agent.stream.hasEvents || this.#grokHome === null || this.#cwd === null) {
      finalize();
      return;
    }
    const childId = update.child_session_id ?? agent.childSessionId ?? update.subagent_id;
    replayGrokJournal(grokSessionDir(this.#grokHome, this.#cwd, childId), agent.stream)
      .then(finalize, finalize);
  }

  #onTurnCompleted(rawUsage: unknown): void {
    const usage = parseGrokUsage(rawUsage, this.#contextWindow);
    if (usage === null) {
      return;
    }
    this.#turnUsage = usage;
    this.#sink.event({ type: "usage", usage });
  }

  #onBackgroundEvent(event: BackgroundTask): void {
    const id = event.task_id ?? event.sessionUpdate;
    if (event.sessionUpdate === "task_backgrounded"
      || event.sessionUpdate === "scheduled_task_created") {
      this.#backgroundTasks.add(id);
    } else {
      this.#backgroundTasks.delete(id);
    }
    this.#sink.event({ type: "background", tasks: this.#backgroundTasks.size });
  }

  #syncTodos(rawInput: unknown): void {
    const parsed = TodoWriteInput.safeParse(rawInput);
    if (!parsed.success) {
      return;
    }
    const entries: ChecklistEntry[] = [];
    for (const item of parsed.data.todos) {
      const content = (item.content ?? item.text ?? "").trim();
      if (content !== "") {
        entries.push({ content, status: stepStatusOf(item.status ?? "pending") });
      }
    }
    if (entries.length > 0) {
      this.#sink.plan.sync(entries);
    }
  }

  #findUnlinked(description: string | undefined): TrackedSubagent | undefined {
    const unlinked = [...this.#agents.values()].filter(
      (agent) => agent.running && agent.subagentId === null,
    );
    if (description !== undefined) {
      const target = firstLine(description);
      const matched = unlinked.find((agent) => agent.description === target);
      if (matched !== undefined) {
        return matched;
      }
    }
    return unlinked[0];
  }

  #attachChild(agent: TrackedSubagent, subagentId: string, childSessionId: string): void {
    agent.link(subagentId, childSessionId);
    this.#bySubagentId.set(subagentId, agent);
    this.#byChildSessionId.set(childSessionId, agent);
    const queued = this.#buffered.get(childSessionId);
    if (queued === undefined) {
      return;
    }
    this.#buffered.delete(childSessionId);
    for (const entry of queued) {
      if (!agent.running) {
        break;
      }
      if (entry.kind === "update") {
        agent.stream.ingestUpdate(entry.update);
      } else {
        agent.stream.ingestXaiUpdate(entry.params);
      }
    }
  }

  #finishNow(
    agent: TrackedSubagent,
    outcome: Outcome,
    rawSummary: string | null,
    usage: SubagentUsage | null,
  ): void {
    if (!agent.running) {
      return;
    }
    agent.markStopped();
    const summary = rawSummary === null || rawSummary.trim() === ""
      ? agent.stream.summary
      : head(rawSummary.trim(), SUMMARY_BOUND);
    const meaningfulUsage = usage !== null && (usage.tokens > 0 || usage.tools > 0)
      ? usage
      : null;
    this.#sink.event({
      type: "subagent.ended",
      key: agent.key,
      outcome,
      summary,
      usage: meaningfulUsage,
    });
  }
}
