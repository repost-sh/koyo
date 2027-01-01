import { join } from "node:path";

import { z } from "zod";

import type { SubagentUsage, Usage } from "../../protocol/model";
import { blockText, mapToolCall } from "../acp/mapping";
import { type SessionUpdate, SessionUpdateParams, type ToolCallPayload } from "../acp/schema";
import type { DriverEvent, Outcome, SubagentStart } from "../provider";
import { firstLine, head, text, type ToolBody } from "../shared/bounds";
import { parsedJson, readText } from "../shared/files";
import { mapGrokTool } from "./tools";

export const SUMMARY_BOUND = 4 * 1024;
const TICKS_PER_USD = 10_000_000_000;

const GrokRawUsage = z.object({
  inputTokens: z.number().nonnegative().optional(),
  outputTokens: z.number().nonnegative().optional(),
  cachedReadTokens: z.number().nonnegative().optional(),
  cacheCreationTokens: z.number().nonnegative().optional(),
  totalTokens: z.number().nonnegative().optional(),
  costUsdTicks: z.number().nonnegative().optional(),
}).loose();

const JournalLine = z.object({
  method: z.string(),
  params: z.unknown(),
}).loose();

const SubagentSpawnedUpdate = z.object({
  sessionUpdate: z.literal("subagent_spawned"),
  subagent_id: z.string().min(1),
  child_session_id: z.string().min(1).optional(),
  subagent_type: z.string().nullish(),
  description: z.string().nullish(),
  effective_model_id: z.string().nullish(),
  model: z.string().nullish(),
}).loose();

const SubagentProgressUpdate = z.object({
  sessionUpdate: z.literal("subagent_progress"),
  subagent_id: z.string().min(1),
  tool_call_count: z.number().nonnegative().optional(),
  context_window_tokens: z.number().nonnegative().optional(),
}).loose();

const SubagentFinishedUpdate = z.object({
  sessionUpdate: z.literal("subagent_finished"),
  subagent_id: z.string().min(1),
  child_session_id: z.string().min(1).optional(),
  status: z.string().optional(),
  error: z.string().nullish(),
  output: z.string().nullish(),
  tool_calls: z.number().nonnegative().optional(),
  tokens_used: z.number().nonnegative().optional(),
}).loose();

const TurnCompletedUpdate = z.object({
  sessionUpdate: z.literal("turn_completed"),
  usage: GrokRawUsage.optional(),
}).loose();

const ModelChangedUpdate = z.object({
  sessionUpdate: z.literal("model_changed"),
  context_window_selection: z.number().int().positive().optional(),
}).loose();

const BackgroundTaskEvent = z.object({
  sessionUpdate: z.enum([
    "task_backgrounded",
    "task_completed",
    "scheduled_task_created",
    "scheduled_task_deleted",
  ]),
  task_id: z.string().optional(),
}).loose();

export const XaiUpdate = z.union([
  SubagentSpawnedUpdate,
  SubagentProgressUpdate,
  SubagentFinishedUpdate,
  TurnCompletedUpdate,
  ModelChangedUpdate,
  BackgroundTaskEvent,
]);
export type XaiUpdate = z.infer<typeof XaiUpdate>;

export const XaiEnvelope = z.object({
  sessionId: z.string().min(1).optional(),
  update: z.record(z.string(), z.unknown()),
}).loose();

const XaiTurnCompleted = z.object({
  update: TurnCompletedUpdate,
}).loose();

const TodoEntry = z.object({
  content: z.string().optional(),
  text: z.string().optional(),
  status: z.string().optional(),
}).loose();

export const TodoWriteInput = z.object({
  todos: z.array(TodoEntry),
}).loose();

export type SubagentSpawned = z.infer<typeof SubagentSpawnedUpdate>;
export type SubagentProgress = z.infer<typeof SubagentProgressUpdate>;
export type SubagentFinished = z.infer<typeof SubagentFinishedUpdate>;
export type BackgroundTask = z.infer<typeof BackgroundTaskEvent>;

/** Extracts final subagent usage counts from a `subagent_finished` update. */
export function usageFromFinished(update: SubagentFinished): SubagentUsage | null {
  if (update.tokens_used === undefined && update.tool_calls === undefined) {
    return null;
  }
  return {
    tokens: Math.trunc(update.tokens_used ?? 0),
    tools: Math.trunc(update.tool_calls ?? 0),
  };
}

/** Converts Grok's `turn_completed.usage` payload into Koyo's `Usage`. */
export function parseGrokUsage(raw: unknown, contextWindow: number | null = null): Usage | null {
  const parsed = GrokRawUsage.safeParse(raw);
  if (!parsed.success) {
    return null;
  }
  const u = parsed.data;
  const inputTokens = Math.trunc(u.inputTokens ?? 0);
  const outputTokens = Math.trunc(u.outputTokens ?? 0);
  const cacheReadTokens = Math.trunc(u.cachedReadTokens ?? 0);
  const cacheCreationTokens = Math.trunc(u.cacheCreationTokens ?? 0);
  if (inputTokens === 0 && outputTokens === 0 && cacheReadTokens === 0
    && cacheCreationTokens === 0 && u.costUsdTicks === undefined) {
    return null;
  }
  const costUsd = u.costUsdTicks === undefined ? null : u.costUsdTicks / TICKS_PER_USD;
  return {
    inputTokens,
    outputTokens,
    cacheReadTokens,
    cacheCreationTokens,
    costUsd,
    contextTokens: inputTokens > 0 ? inputTokens : null,
    contextWindow,
  };
}

/**
 * Projects a Grok child session's `session/update` and `_x.ai/session_notification` stream
 * into Koyo's native `subagent.event` timeline items and summary/usage stats.
 */
export class GrokSubagentStream {
  readonly #key: string;
  readonly #emit: (event: DriverEvent) => void;
  readonly #tools = new Map<string, ToolBody>();
  #stream: { readonly kind: "assistant_text" | "reasoning"; readonly key: string; text: string }
    | undefined;

  #seq = 0;
  #lastAssistant: string | null = null;
  #tokens = 0;
  #toolCount = 0;
  #received = false;

  constructor(key: string, emit: (event: DriverEvent) => void) {
    this.#key = key;
    this.#emit = emit;
  }

  get hasEvents(): boolean {
    return this.#received;
  }

  get summary(): string | null {
    const raw = this.#stream?.kind === "assistant_text"
      ? this.#stream.text.trim()
      : this.#lastAssistant;
    return raw === null || raw === "" ? null : head(raw, SUMMARY_BOUND);
  }

  get usage(): SubagentUsage {
    return { tokens: this.#tokens, tools: this.#toolCount };
  }

  /** Projects an already-parsed child ACP `SessionUpdate` into this subagent's timeline. */
  ingestUpdate(update: SessionUpdate): void {
    this.#received = true;
    switch (update.sessionUpdate) {
      case "agent_message_chunk": {
        this.#appendStream("assistant_text", blockText(update.content));
        return;
      }
      case "agent_thought_chunk": {
        this.#appendStream("reasoning", blockText(update.content));
        return;
      }
      case "tool_call":
      case "tool_call_update": {
        this.#ingestTool(update);
        break;
      }
      case "user_message_chunk":
      case "plan":
      case "available_commands_update":
      case "current_mode_update":
      case "config_option_update":
      case "session_info_update":
      case "usage_update":
      case "unknown": {
        break;
      }
    }
  }

  /** Extracts token counts from a child `_x.ai` `turn_completed` notification payload. */
  ingestXaiUpdate(params: unknown): void {
    const done = XaiTurnCompleted.safeParse(params);
    if (done.success && done.data.update.usage !== undefined) {
      const u = done.data.update.usage;
      const total = u.totalTokens ?? ((u.inputTokens ?? 0) + (u.outputTokens ?? 0));
      if (total > 0) {
        this.#tokens = Math.max(this.#tokens, Math.trunc(total));
      }
    }
  }

  /** Flushes any open stream, releases tracked tool payloads, and returns final summary/usage. */
  finish(): { readonly summary: string | null; readonly usage: SubagentUsage } {
    this.#flushStream();
    this.#tools.clear();
    return { summary: this.summary, usage: this.usage };
  }

  #ingestTool(call: ToolCallPayload): void {
    const prev = this.#tools.get(call.toolCallId);
    const mapped = mapGrokTool(call, mapToolCall(call, prev), prev);
    const { body: item, status } = mapped;
    const itemKey = `tool:${call.toolCallId}`;
    if (prev === undefined) {
      this.#flushStream();
      this.#toolCount += 1;
      this.#tools.set(call.toolCallId, item);
      this.#emit({
        type: "subagent.event",
        key: this.#key,
        event: { type: "item.started", key: itemKey, item },
      });
      this.#emit({
        type: "subagent.changed",
        key: this.#key,
        change: { progress: firstLine(item.payload.label) },
      });
      if (status === "running") {
        return;
      }
    } else {
      this.#tools.set(call.toolCallId, item);
    }
    this.#emit({
      type: "subagent.event",
      key: this.#key,
      event: { type: "item.updated", key: itemKey, item, status },
    });
  }

  #appendStream(kind: "assistant_text" | "reasoning", piece: string): void {
    if (piece === "") {
      return;
    }
    if (this.#stream?.kind !== kind) {
      this.#flushStream();
      this.#seq += 1;
      const itemKey = `${kind}:${String(this.#seq)}`;
      this.#stream = { kind, key: itemKey, text: "" };
      this.#emit({
        type: "subagent.event",
        key: this.#key,
        event: { type: "item.started", key: itemKey, item: { kind, payload: { text: "" } } },
      });
    }
    this.#stream.text += piece;
    this.#emit({
      type: "subagent.event",
      key: this.#key,
      event: { type: "item.appended", key: this.#stream.key, text: piece },
    });
  }

  #flushStream(): void {
    const stream = this.#stream;
    if (stream === undefined) {
      return;
    }
    this.#stream = undefined;
    if (stream.kind === "assistant_text" && stream.text.trim() !== "") {
      this.#lastAssistant = stream.text.trim();
    }
    this.#emit({
      type: "subagent.event",
      key: this.#key,
      event: {
        type: "item.updated",
        key: stream.key,
        item: { kind: stream.kind, payload: { text: stream.text } },
        status: "completed",
      },
    });
  }
}

/**
 * Fallback reader that replays a child session's `updates.jsonl` into `stream` when a subagent
 * completed without streaming live `session/update` notifications over JSON-RPC.
 */
export async function replayGrokJournal(
  sessionDir: string,
  stream: GrokSubagentStream,
): Promise<void> {
  const content = await readText(join(sessionDir, "updates.jsonl"));
  if (content === null || content === "") {
    return;
  }
  for (const line of content.split("\n")) {
    const trimmed = line.trim();
    if (trimmed !== "") {
      ingestJournalLine(trimmed, stream);
    }
  }
}

/** Builds Koyo's `SubagentStart` payload from a Grok `spawn_subagent` tool call. */
export function subagentStartFrom(
  call: ToolCallPayload,
  fields: Readonly<Record<string, unknown>>,
): SubagentStart {
  const fallbackTitle = call.title === null || call.title === undefined
    || call.title === "spawn_subagent"
    ? "Subagent"
    : call.title;
  const description = text(fields, "description")
    ?? text(fields, "subagent_type")
    ?? fallbackTitle;
  return {
    description: firstLine(description),
    agentType: text(fields, "subagent_type") ?? null,
    prompt: text(fields, "prompt") ?? "",
    model: null,
    effort: null,
  };
}

/** Extracts plain text output from a completed ACP tool call payload. */
export function toolOutputText(call: ToolCallPayload): string | null {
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

/** Maps a Grok `subagent_finished.status` string to a Koyo `Outcome`. */
export function outcomeFromGrok(status: string | undefined): Outcome {
  switch ((status ?? "").toLowerCase()) {
    case "completed":
    case "success":
    case "done": {
      return "completed";
    }
    case "failed":
    case "error": {
      return "failed";
    }
    default: {
      return "interrupted";
    }
  }
}

/** Merges Grok-reported final subagent stats with streamed child counts. */
export function mergeSubagentUsage(
  reported: SubagentUsage | null,
  streamed: SubagentUsage,
): SubagentUsage {
  if (reported === null) {
    return streamed;
  }
  return {
    tokens: Math.max(reported.tokens, streamed.tokens),
    tools: Math.max(reported.tools, streamed.tools),
  };
}

/** Returns `value` when non-blank, else `null`. */
export function nonEmptyText(value: string | null | undefined): string | null {
  return value === null || value === undefined || value.trim() === "" ? null : value;
}

function ingestJournalLine(line: string, stream: GrokSubagentStream): void {
  const raw = parsedJson(line);
  const envelope = JournalLine.safeParse(raw);
  if (!envelope.success) {
    return;
  }
  if (envelope.data.method === "session/update") {
    const parsed = SessionUpdateParams.safeParse(envelope.data.params);
    if (parsed.success) {
      stream.ingestUpdate(parsed.data.update);
    }
  } else if (envelope.data.method === "_x.ai/session/update") {
    stream.ingestXaiUpdate(envelope.data.params);
  }
}
