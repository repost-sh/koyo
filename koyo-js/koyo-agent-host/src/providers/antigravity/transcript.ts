import { join } from "node:path";

import { z } from "zod";

import type { Item, SubagentUsage } from "../../protocol/model";
import type { ItemEvent, SubagentEvent } from "../provider";
import { fieldsOf, firstLine, head, tail, text, type ToolBody } from "../shared/bounds";
import { fileSize, parsedJson } from "../shared/files";
import { antigravityTranscriptTool, transcriptLabel } from "./tools";

const POLL_MS = 750;
const SUMMARY_BOUND = 4 * 1024;
const TASK_START = /background task with task id:\s*(\S+)/u;
const TASK_DONE = /Task id "([^"]+)" finished/gu;
const SENDER_WAKE = /\bsender=(\S+\/task-\d+)\b/u;
const EXIT_NONZERO = /Command exited with code [1-9]/u;

export const TranscriptToolCall = z.object({
  name: z.string(),
  args: z.unknown().optional(),
});

const TranscriptLine = z.object({
  step_index: z.number().int().nonnegative(),
  source: z.string().optional(),
  type: z.string().optional(),
  status: z.string().optional(),
  model: z.string().optional(),
  input_tokens: z.number().nonnegative().optional(),
  output_tokens: z.number().nonnegative().optional(),
  content: z.string().optional(),
  thinking: z.string().optional(),
  exit_code: z.number().int().optional(),
  tool_calls: z.array(TranscriptToolCall).optional(),
});
type TranscriptLine = z.infer<typeof TranscriptLine>;

interface PendingCall {
  readonly key: string;
  readonly body: ToolBody;
  readonly isDaemon: boolean;
  readonly killTaskId: string | null;
}

/** Callbacks receiving projected Koyo subagent events from a child conversation's JSONL log. */
export interface TranscriptCallbacks {
  readonly emit: (event: SubagentEvent) => void;
  readonly onIdle?: ((summary: string | null, usage: SubagentUsage) => void) | undefined;
  readonly onActive?: (() => void) | undefined;
}

/**
 * Incremental byte-offset line reader for a session's `transcript_full.jsonl` log.
 */
export class TranscriptCursor {
  readonly #path: string;
  #offset = 0;
  #remainder = "";
  #reading = false;

  constructor(brainDir: string) {
    this.#path = join(brainDir, ".system_generated", "logs", "transcript_full.jsonl");
  }

  /** Appended non-empty lines since the previous read, or `null` while another read runs. */
  async readLines(): Promise<string[] | null> {
    if (this.#reading) {
      return null;
    }
    this.#reading = true;
    try {
      const size = await fileSize(this.#path);
      if (size === null || size <= this.#offset) {
        return [];
      }
      const chunk = await Bun.file(this.#path).slice(this.#offset, size).text();
      this.#offset = size;
      const combined = `${this.#remainder}${chunk}`;
      const lines = combined.split("\n");
      this.#remainder = lines.pop() ?? "";
      return lines.map((line) => line.trim()).filter((line) => line !== "");
    } finally {
      this.#reading = false;
    }
  }
}

/**
 * Incrementally reads an Antigravity child conversation's `transcript_full.jsonl` and projects
 * its reasoning, replies, tool calls, background tasks, model, and usage into `SubagentEvent`s.
 */
export class TranscriptTailer {
  readonly #key: string;
  readonly #cursor: TranscriptCursor;
  readonly #callbacks: TranscriptCallbacks;
  readonly #pending: PendingCall[] = [];
  readonly #backgroundTasks = new Map<string, PendingCall>();
  #model: string | null = null;
  #tokens = 0;
  #tools = 0;
  #lastSummary: string | null = null;
  #lastSentMessage: string | null = null;
  #timer: Timer | undefined;
  #idle = false;
  #stopped = false;

  constructor(key: string, brainDir: string, callbacks: TranscriptCallbacks) {
    this.#key = key;
    this.#cursor = new TranscriptCursor(brainDir);
    this.#callbacks = callbacks;
  }

  get summary(): string | null {
    return this.#lastSentMessage ?? this.#lastSummary;
  }

  get usage(): SubagentUsage {
    return { tokens: this.#tokens, tools: this.#tools };
  }

  /** Begins polling the transcript file for newly appended lines. */
  start(intervalMs: number = POLL_MS): void {
    if (this.#stopped || this.#timer !== undefined) {
      return;
    }
    this.#pollNow();
    this.#timer = setInterval(() => {
      this.#pollNow();
    }, intervalMs);
  }

  /** Flushes any remaining unread transcript bytes before stopping the tailer. */
  async finish(): Promise<{ readonly summary: string | null; readonly usage: SubagentUsage }> {
    clearTimeout(this.#timer);
    this.#timer = undefined;
    if (!this.#stopped) {
      await this.poll().catch(() => {});
    }
    const result = { summary: this.summary, usage: this.usage };
    this.stop();
    return result;
  }

  /** Stops polling and discards pending tool and background task state. */
  stop(): void {
    this.#stopped = true;
    clearTimeout(this.#timer);
    this.#timer = undefined;
    this.#pending.length = 0;
    this.#backgroundTasks.clear();
  }

  /** Reads any newly appended bytes once; exported for deterministic unit tests. */
  async poll(): Promise<void> {
    if (this.#stopped) {
      return;
    }
    const lines = await this.#cursor.readLines();
    if (lines === null) {
      return;
    }
    for (const line of lines) {
      this.#ingestLine(line);
    }
  }

  #pollNow(): void {
    this.poll().catch(() => {});
  }

  #ingestLine(raw: string): void {
    const parsed = TranscriptLine.safeParse(parsedJson(raw));
    if (!parsed.success) {
      return;
    }
    const entry = parsed.data;
    if (entry.type === "PLANNER_RESPONSE") {
      this.#handlePlanner(entry);
    } else if (entry.type === "GENERIC") {
      this.#handleGeneric(entry);
    } else if (entry.type === "SYSTEM_MESSAGE") {
      this.#handleSystemMessage(entry);
    }
  }

  #handlePlanner(entry: TranscriptLine): void {
    this.#clearPending();
    if (this.#idle && entry.status !== "CANCELED") {
      this.#idle = false;
      this.#callbacks.onActive?.();
    }
    this.#recordUsage(entry);
    const step = String(entry.step_index);
    if (entry.thinking !== undefined && entry.thinking.trim() !== "") {
      this.#item({
        type: "item.updated",
        key: `think:${step}`,
        item: { kind: "reasoning", payload: { text: entry.thinking } },
        status: "completed",
      });
    }
    if (entry.content !== undefined && entry.content.trim() !== "") {
      this.#lastSummary = head(entry.content.trim(), SUMMARY_BOUND);
      this.#item({
        type: "item.updated",
        key: `text:${step}`,
        item: { kind: "assistant_text", payload: { text: entry.content } },
        status: "completed",
      });
    }
    const calls = entry.status === "CANCELED" ? [] : (entry.tool_calls ?? []);
    for (const [index, call] of calls.entries()) {
      if (call.name === "send_message") {
        const msg = text(fieldsOf(call.args), "Message")?.trim() ?? "";
        if (msg !== "") {
          this.#lastSentMessage = head(msg, SUMMARY_BOUND);
        }
      }
      this.#startCall(step, index, call);
    }
    if (entry.status === "DONE" && calls.length === 0
      && this.#pending.length === 0 && this.#backgroundTasks.size === 0) {
      this.#idle = true;
      this.#callbacks.onIdle?.(this.summary, this.usage);
    }
  }

  #clearPending(): void {
    for (const pending of this.#pending) {
      this.#item({
        type: "item.updated",
        key: pending.key,
        item: pending.body,
        status: "interrupted",
      });
    }
    this.#pending.length = 0;
  }

  #recordUsage(entry: TranscriptLine): void {
    const added = (entry.input_tokens ?? 0) + (entry.output_tokens ?? 0);
    const toolCount = entry.status === "CANCELED" ? 0 : (entry.tool_calls?.length ?? 0);
    this.#tokens += added;
    this.#tools += toolCount;
    const modelChanged = entry.model !== undefined && entry.model !== this.#model;
    if (modelChanged && entry.model !== undefined) {
      this.#model = entry.model;
    }
    const progress = progressLabel(entry);
    if (modelChanged || added > 0 || toolCount > 0 || progress !== undefined) {
      this.#callbacks.emit({
        type: "subagent.changed",
        key: this.#key,
        change: {
          ...(modelChanged && this.#model !== null ? { model: this.#model } : {}),
          ...(progress === undefined ? {} : { progress }),
          usage: this.usage,
        },
      });
    }
  }

  #startCall(step: string, index: number, call: z.infer<typeof TranscriptToolCall>): void {
    const key = `call:${step}:${String(index)}`;
    const body = antigravityTranscriptTool(call.name, call.args);
    const fields = fieldsOf(call.args);
    const isDaemon = fields["IsDaemon"] === true;
    const killTaskId = call.name === "manage_task" && text(fields, "Action") === "kill"
      ? (text(fields, "TaskId") ?? null)
      : null;
    this.#pending.push({ key, body, isDaemon, killTaskId });
    this.#item({ type: "item.started", key, item: body });
  }

  #handleGeneric(entry: TranscriptLine): void {
    const pending = this.#pending.shift();
    if (pending === undefined) {
      return;
    }
    if (pending.killTaskId !== null) {
      this.#backgroundTasks.delete(pending.killTaskId);
    }
    const status = genericStatus(entry);
    const rawContent = entry.content ?? "";
    const output = rawContent === ""
      ? pending.body.payload.output
      : tail(stripTimestamps(rawContent));
    const exitCode = entry.exit_code ?? pending.body.payload.exitCode;
    const updated: ToolBody = {
      kind: "tool",
      payload: { ...pending.body.payload, output, exitCode },
    };
    if (entry.status === "RUNNING" && !pending.isDaemon) {
      const taskId = TASK_START.exec(rawContent)?.[1];
      if (taskId !== undefined) {
        this.#backgroundTasks.set(taskId, { ...pending, body: updated });
      }
    }
    this.#item({ type: "item.updated", key: pending.key, item: updated, status });
  }

  #handleSystemMessage(entry: TranscriptLine): void {
    const content = entry.content ?? "";
    const finished = new Set<string>();
    for (const match of content.matchAll(TASK_DONE)) {
      if (match[1] !== undefined) {
        finished.add(match[1]);
      }
    }
    if (finished.size === 0 && !content.includes("still running")) {
      const sender = SENDER_WAKE.exec(content)?.[1];
      if (sender !== undefined) {
        finished.add(sender);
      }
    }
    for (const taskId of finished) {
      const pending = this.#backgroundTasks.get(taskId);
      if (pending === undefined) {
        continue;
      }
      this.#backgroundTasks.delete(taskId);
      const status: Item["status"] = EXIT_NONZERO.test(content) ? "failed" : "completed";
      const updated: ToolBody = {
        kind: "tool",
        payload: { ...pending.body.payload, output: tail(content) },
      };
      this.#item({ type: "item.updated", key: pending.key, item: updated, status });
    }
  }

  #item(event: ItemEvent): void {
    this.#callbacks.emit({ type: "subagent.event", key: this.#key, event });
  }
}

function progressLabel(entry: TranscriptLine): string | undefined {
  const first = entry.status === "CANCELED" ? undefined : entry.tool_calls?.[0];
  if (first !== undefined) {
    return firstLine(transcriptLabel(first.name, first.args));
  }
  return entry.content === undefined || entry.content.trim() === ""
    ? undefined
    : firstLine(entry.content.trim());
}

function genericStatus(entry: TranscriptLine): Item["status"] {
  if (entry.status === "ERROR" || (entry.exit_code !== undefined && entry.exit_code !== 0)) {
    return "failed";
  }
  return entry.status === "RUNNING" ? "running" : "completed";
}

function stripTimestamps(content: string): string {
  return content.replace(/^Created At:[^\n]*\n(?:Completed At:[^\n]*\n)?/u, "");
}
