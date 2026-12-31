import { stat } from "node:fs/promises";
import { join } from "node:path";

import { z } from "zod";

import type { Item, SubagentUsage } from "../../protocol/model";
import { toolFamily } from "../acp/mapping";
import type { ItemEvent, SubagentEvent } from "../provider";
import { bounded, fieldsOf, firstLine, head, tail, text, type ToolBody } from "../shared/bounds";
import { parsedJson } from "../shared/files";

const POLL_MS = 750;
const SUMMARY_BOUND = 4 * 1024;

const TranscriptToolCall = z.object({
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
}

/** Callbacks receiving projected Koyo subagent events from a child conversation's JSONL log. */
export interface TranscriptCallbacks {
  readonly emit: (event: SubagentEvent) => void;
  readonly onIdle?: ((summary: string | null, usage: SubagentUsage) => void) | undefined;
}

/**
 * Incrementally reads an Antigravity child conversation's `transcript_full.jsonl` and projects
 * its reasoning, replies, tool calls, model, and usage into Koyo `SubagentEvent`s.
 */
export class TranscriptTailer {
  readonly #key: string;
  readonly #path: string;
  readonly #callbacks: TranscriptCallbacks;
  readonly #pending: PendingCall[] = [];
  #offset = 0;
  #remainder = "";
  #model: string | null = null;
  #tokens = 0;
  #tools = 0;
  #lastSummary: string | null = null;
  #timer: Timer | undefined;
  #reading = false;
  #stopped = false;

  constructor(key: string, brainDir: string, callbacks: TranscriptCallbacks) {
    this.#key = key;
    this.#path = join(brainDir, ".system_generated", "logs", "transcript_full.jsonl");
    this.#callbacks = callbacks;
  }

  get summary(): string | null {
    return this.#lastSummary;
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

  /** Stops polling and discards pending tool state. */
  stop(): void {
    this.#stopped = true;
    clearTimeout(this.#timer);
    this.#timer = undefined;
    this.#pending.length = 0;
  }

  /** Reads any newly appended bytes once; exported for deterministic unit tests. */
  async poll(): Promise<void> {
    if (this.#stopped || this.#reading) {
      return;
    }
    this.#reading = true;
    try {
      const size = await fileSize(this.#path);
      if (size === null || size <= this.#offset) {
        return;
      }
      const chunk = await Bun.file(this.#path).slice(this.#offset, size).text();
      this.#offset = size;
      this.#ingestChunk(chunk);
    } finally {
      this.#reading = false;
    }
  }

  #pollNow(): void {
    this.poll().catch(() => {});
  }

  #ingestChunk(chunk: string): void {
    const combined = `${this.#remainder}${chunk}`;
    const lines = combined.split("\n");
    this.#remainder = lines.pop() ?? "";
    for (const raw of lines) {
      const trimmed = raw.trim();
      if (trimmed !== "") {
        this.#ingestLine(trimmed);
      }
    }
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
    }
  }

  #handlePlanner(entry: TranscriptLine): void {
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
    const calls = entry.tool_calls ?? [];
    for (const [index, call] of calls.entries()) {
      this.#startCall(step, index, call);
    }
    if (calls.length === 0 && entry.status === "DONE" && this.#pending.length === 0) {
      this.#callbacks.onIdle?.(this.#lastSummary, this.usage);
    }
  }

  #recordUsage(entry: TranscriptLine): void {
    const added = (entry.input_tokens ?? 0) + (entry.output_tokens ?? 0);
    const toolCount = entry.tool_calls?.length ?? 0;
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
    const body = toolBodyOf(call.name, call.args);
    this.#pending.push({ key, body });
    this.#item({ type: "item.started", key, item: body });
  }

  #handleGeneric(entry: TranscriptLine): void {
    const pending = this.#pending.shift();
    if (pending === undefined) {
      return;
    }
    const status = genericStatus(entry);
    const output = entry.content === undefined || entry.content === ""
      ? pending.body.payload.output
      : tail(stripTimestamps(entry.content));
    const exitCode = entry.exit_code ?? pending.body.payload.exitCode;
    const updated: ToolBody = {
      kind: "tool",
      payload: { ...pending.body.payload, output, exitCode },
    };
    this.#item({ type: "item.updated", key: pending.key, item: updated, status });
  }

  #item(event: ItemEvent): void {
    this.#callbacks.emit({ type: "subagent.event", key: this.#key, event });
  }
}

function progressLabel(entry: TranscriptLine): string | undefined {
  const first = entry.tool_calls?.[0];
  if (first !== undefined) {
    return firstLine(labelFor(first.name, first.args));
  }
  return entry.content === undefined || entry.content.trim() === ""
    ? undefined
    : firstLine(entry.content.trim());
}

function toolBodyOf(name: string, args: unknown): ToolBody {
  const fields = fieldsOf(args);
  const path = text(fields, "Path") ?? text(fields, "file_path") ?? text(fields, "path");
  return {
    kind: "tool",
    payload: {
      name,
      family: toolFamily(undefined, name),
      label: labelFor(name, args),
      input: args === undefined ? null : bounded(args),
      output: null,
      exitCode: null,
      patch: null,
      files: path === undefined ? [] : [path],
      server: null,
      images: [],
    },
  };
}

function labelFor(name: string, args: unknown): string {
  const fields = fieldsOf(args);
  const detail = text(fields, "toolSummary")
    ?? text(fields, "CommandLine")
    ?? text(fields, "Path")
    ?? text(fields, "query")
    ?? text(fields, "Recipient");
  return detail === undefined ? firstLine(name) : `${firstLine(name)}: ${firstLine(detail)}`;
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

async function fileSize(path: string): Promise<number | null> {
  try {
    return (await stat(path)).size;
  } catch {
    return null;
  }
}
