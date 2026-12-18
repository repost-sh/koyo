import type { AccountLimits } from "../../protocol/limits";
import type { Command } from "../../protocol/methods";
import type { SessionSink } from "../provider";
import type { ToolBody } from "../shared/bounds";
import { blockText, commandsOf, mapPlan, mapToolCall } from "./mapping";
import { usageFromAcp } from "./results";
import type { ConfigOption, Meta, SessionUpdate, UsageUpdate } from "./schema";

interface StreamItem {
  readonly kind: "assistant_text" | "reasoning";
  readonly key: string;
  text: string;
}

/** Callbacks for session-level updates emitted alongside timeline streaming. */
export interface StreamCallbacks {
  readonly onOptions: (options: readonly ConfigOption[]) => void;
  readonly onCommands: (commands: Command[]) => void;
  readonly onMode: (modeId: string) => void;
  readonly onMeta: (meta: Meta) => void;
  readonly extractLimits?: ((meta: Meta) => AccountLimits | null) | undefined;
}

/**
 * Translates ACP `session/update` notifications into Koyo timeline `DriverEvent`s,
 * coalescing streaming text/reasoning chunks and tracking tool call state per turn.
 */
export class AcpStream {
  readonly #sink: SessionSink;
  readonly #callbacks: StreamCallbacks;
  #turnSeq = 0;
  #replaying = false;
  #planStarted = false;
  #lastUsage: UsageUpdate | undefined;
  #stream: StreamItem | undefined;
  readonly #tools = new Map<string, ToolBody>();
  readonly #declined = new Set<string>();

  constructor(sink: SessionSink, callbacks: StreamCallbacks) {
    this.#sink = sink;
    this.#callbacks = callbacks;
  }

  get replaying(): boolean {
    return this.#replaying;
  }

  set replaying(value: boolean) {
    this.#replaying = value;
  }

  get lastUsage(): UsageUpdate | undefined {
    return this.#lastUsage;
  }

  /** Resets per-turn item tracking for a newly started turn. */
  beginTurn(): void {
    this.#turnSeq += 1;
    this.#planStarted = false;
    this.#lastUsage = undefined;
    this.#tools.clear();
    this.#declined.clear();
    this.#stream = undefined;
  }

  /** Closes any open streaming item and releases per-turn tool/usage caches. */
  endTurn(): void {
    this.flush();
    this.#planStarted = false;
    this.#lastUsage = undefined;
    this.#tools.clear();
    this.#declined.clear();
  }

  /** Marks a tool call as declined by the user and updates its timeline row if shown. */
  markDeclined(toolCallId: string): void {
    this.#declined.add(toolCallId);
    const prev = this.#tools.get(toolCallId);
    if (prev !== undefined) {
      this.#sink.event({
        type: "item.updated",
        key: `tool:${toolCallId}`,
        item: prev,
        status: "declined",
      });
    }
  }

  /** Closes any open streaming text or reasoning item as completed. */
  flush(): void {
    const stream = this.#stream;
    if (stream === undefined) {
      return;
    }
    this.#stream = undefined;
    this.#sink.event({
      type: "item.updated",
      key: stream.key,
      item: { kind: stream.kind, payload: { text: stream.text } },
      status: "completed",
    });
  }

  /** Handles one parsed ACP `session/update` payload. */
  handle(update: SessionUpdate): void {
    switch (update.sessionUpdate) {
      case "config_option_update": {
        this.#callbacks.onOptions(update.configOptions);
        return;
      }
      case "available_commands_update": {
        this.#callbacks.onCommands(commandsOf(update.availableCommands));
        return;
      }
      case "current_mode_update": {
        this.#callbacks.onMode(update.currentModeId);
        return;
      }
      case "session_info_update": {
        if (!this.#replaying && update.title !== null && update.title !== undefined
          && update.title.trim() !== "") {
          this.#sink.event({ type: "thread.title", title: update.title });
        }
        if (update._meta !== undefined) {
          this.#callbacks.onMeta(update._meta);
        }
        return;
      }
      case "agent_message_chunk":
      case "agent_thought_chunk":
      case "user_message_chunk":
      case "tool_call":
      case "tool_call_update":
      case "plan":
      case "usage_update":
      case "unknown": {
        if (!this.#replaying) {
          this.#handleTimeline(update);
        }
      }
    }
  }

  #handleTimeline(
    update: Exclude<
      SessionUpdate,
      {
        readonly sessionUpdate:
          | "config_option_update"
          | "available_commands_update"
          | "current_mode_update"
          | "session_info_update";
      }
    >,
  ): void {
    switch (update.sessionUpdate) {
      case "agent_message_chunk": {
        this.#append("assistant_text", blockText(update.content));
        return;
      }
      case "agent_thought_chunk": {
        this.#append("reasoning", blockText(update.content));
        return;
      }
      case "tool_call":
      case "tool_call_update": {
        this.#handleTool(update);
        return;
      }
      case "plan": {
        this.flush();
        const key = `plan:${String(this.#turnSeq)}`;
        const item = mapPlan(update.entries);
        if (!this.#planStarted) {
          this.#planStarted = true;
          this.#sink.event({ type: "item.started", key, item });
        }
        this.#sink.event({ type: "item.updated", key, item, status: "completed" });
        return;
      }
      case "usage_update": {
        this.#lastUsage = update;
        this.#sink.event({ type: "usage", usage: usageFromAcp(undefined, update) });
        const limits = update._meta === undefined
          ? null
          : (this.#callbacks.extractLimits?.(update._meta) ?? null);
        if (limits !== null) {
          this.#sink.event({ type: "limits", limits });
        }
        break;
      }
      case "user_message_chunk":
      case "unknown": {
        break;
      }
    }
  }

  #handleTool(
    update: Extract<SessionUpdate, { readonly sessionUpdate: "tool_call" | "tool_call_update" }>,
  ): void {
    const prev = this.#tools.get(update.toolCallId);
    if (prev === undefined) {
      this.flush();
    }
    const mapped = mapToolCall(update, prev, this.#declined.has(update.toolCallId));
    this.#tools.set(update.toolCallId, mapped.body);
    const key = `tool:${update.toolCallId}`;
    if (prev === undefined) {
      this.#sink.event({ type: "item.started", key, item: mapped.body });
      if (mapped.status !== "running") {
        this.#sink.event({ type: "item.updated", key, item: mapped.body, status: mapped.status });
      }
      return;
    }
    this.#sink.event({ type: "item.updated", key, item: mapped.body, status: mapped.status });
  }

  #append(kind: "assistant_text" | "reasoning", text: string): void {
    if (text === "") {
      return;
    }
    if (this.#stream?.kind !== kind) {
      this.flush();
      const key = `${kind}:${String(this.#turnSeq)}:${crypto.randomUUID()}`;
      this.#stream = { kind, key, text: "" };
      this.#sink.event({ type: "item.started", key, item: { kind, payload: { text: "" } } });
    }
    this.#stream.text += text;
    this.#sink.event({ type: "item.appended", key: this.#stream.key, text });
  }
}
