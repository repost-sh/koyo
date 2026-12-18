import type {
  SDKAssistantMessage,
  SDKCompactBoundaryMessage,
  SDKMessage,
  SDKPartialAssistantMessage,
  SDKRateLimitEvent,
  SDKResultMessage,
  SDKStatusMessage,
  SDKSystemMessage,
  SDKUserMessage,
  SDKUserMessageReplay,
} from "@anthropic-ai/claude-agent-sdk";

import { log } from "../../log";
import type { Model } from "../../protocol/methods";
import type { Item, NoticeLevel, Usage } from "../../protocol/model";
import type { DriverEvent, ItemBody, Outcome } from "../provider";
import type { Fields, Json } from "../shared/bounds";
import type { Whose } from "../shared/whose";
import { Background } from "./background";
import { modelName } from "./catalog";
import { accountLimits } from "./limits";
import { classify, type Ending, LIMITED, resultUsage, type Signs } from "./results";
import { settleResults, Steps } from "./steps";
import { Subagents } from "./subagents";
import { Texts } from "./text";
import { Meter } from "./usage";

type System = Extract<SDKMessage, { type: "system" }>;
type CompactionBody = Extract<ItemBody, { kind: "compaction" }>;

interface Compaction {
  readonly key: string;
  body: CompactionBody;
  open: boolean;
}

interface Reply {
  readonly id: string;
  state: "open" | "ended" | "disqualified";
}

const RETRYING = "Claude's API answered with an error; Claude Code is trying again.";
const UNREACHABLE = "Claude's API can't be reached; Claude Code is trying again.";
const UNSAVED = "Claude couldn't save this conversation: the disk is full.";
/** The model the CLI names in a message it makes itself, which no model said. */
const SYNTHETIC = "<synthetic>";

export class Frames {
  /** The subagents of the conversation, whose frames are theirs whatever turn runs. */
  readonly subagents: Subagents;
  /** What runs in the background, which the CLI says whatever turn runs. */
  readonly background: Background;
  readonly #emit: (event: DriverEvent) => void;
  readonly #steps: Steps;
  readonly #meter = new Meter();
  readonly #texts: Texts;
  #turn = "turn";
  #compact = false;
  #compaction: Compaction | undefined;
  #compactions = 0;
  #authFailed = false;
  #overloaded = false;
  #limited: { retryAt: string | null } | null = null;
  #retried = false;
  #reply: Reply | null = null;
  /**
   * The account the process the frames come from was started as, which its limits name and a
   * refusal of its token names.
   */
  #account: string | null = null;
  /** The models the process runs, as it lists them, which name the model of a reply. */
  #models: readonly Model[] = [];
  /**
   * The model of the latest reply heard, whoever's, the turn's or a subagent's: a rate-limit
   * frame, which names none, follows the reply whose use it says.
   */
  #replied: string | null = null;
  /** Whose copy of Claude Code runs, which a refused login says what to do by. */
  readonly #whose: Whose;

  /** Frames of `whose` Claude Code, told to `emit`. */
  constructor(emit: (event: DriverEvent) => void, stopMs: number, whose: Whose) {
    this.#emit = emit;
    this.#whose = whose;
    this.subagents = new Subagents(emit, stopMs);
    this.background = new Background(emit);
    this.#steps = new Steps(emit, this.subagents, null);
    this.#texts = new Texts(emit);
  }

  /** Whether a subagent or a task runs beside the turns now, which ending the process ends. */
  runsBeside(): boolean {
    return this.background.running() || this.subagents.runsBeside();
  }

  /** Readies for a new turn, named `turn`; `compact` when it compacts the conversation. */
  begin(turn: string, compact: boolean): void {
    this.#turn = turn;
    this.#compact = compact;
    this.#compaction = undefined;
    this.#compactions = 0;
    this.#authFailed = false;
    this.#overloaded = false;
    this.#limited = null;
    this.#retried = false;
    this.#reply = null;
    this.#texts.clear();
    this.#steps.begin(turn);
    this.#meter.begin();
  }

  /**
   * Forgets the turn's text, calls and compaction once it has ended as `outcome`, so none of it
   * is kept while the session idles; what was left open, the actor closes (4.5). A subagent
   * the turn waited for goes with it.
   */
  end(outcome: Outcome): void {
    this.#reply = null;
    this.#texts.clear();
    this.#steps.clear();
    this.#compaction = undefined;
    this.subagents.turnEnded(outcome);
  }

  /** The frames come from a process started now as `account` (`Launch.account`). */
  launched(account: string | null): void {
    this.#account = account;
  }

  /** The session's `init`, which names the model whose window the results tell. */
  init(frame: SDKSystemMessage): void {
    this.#meter.model = frame.model;
  }

  /** The process lists the models it runs, `models`. */
  listed(models: readonly Model[]): void {
    this.#models = models;
  }

  /** A frame of the conversation as it comes, whoever's: a reply's names the model that replied. */
  heard(frame: SDKMessage): void {
    this.#replied = replied(frame) ?? this.#replied;
  }

  /** A call seen first in its permission request, its input bounded as `kept`. */
  toolStarted(toolUseId: string, name: string, input: Fields, kept: Json): void {
    this.#steps.start(toolUseId, { name, input, kept });
  }

  /** The person declined a call, whose result then reads as declined. */
  toolDeclined(toolUseId: string): void {
    this.#steps.decline(toolUseId);
    this.subagents.decline(toolUseId);
  }

  /**
   * How the turn's `result` ended it, `interrupted` when the person asked it to stop, and
   * what it used; a `/compact` that didn't compact says why in its result, shown as a notice
   * (T3 adapter pitfall 39).
   */
  result(result: SDKResultMessage, interrupted: boolean): { ending: Ending; usage: Usage } {
    this.#meter.learn(result);
    const usage = resultUsage(result, this.#meter.context());
    const ending = classify(result, this.signs(interrupted), this.#account, this.#whose);
    if (this.#compact && !this.compacted && result.subtype === "success" && !result.is_error) {
      this.#notice("info", result.result.trim());
    }
    return { ending, usage };
  }

  /** Maps one frame credited to the running turn. */
  frame(frame: SDKMessage): void {
    switch (frame.type) {
      case "stream_event": {
        this.#stream(frame);
        return;
      }
      case "assistant": {
        this.#assistant(frame);
        return;
      }
      case "user": {
        this.#user(frame);
        return;
      }
      case "system": {
        this.#system(frame);
        return;
      }
      case "rate_limit_event": {
        this.#rateLimit(frame);
        return;
      }
      case "auth_status": {
        this.#notice("error", frame.error ?? "");
        return;
      }
      case "result":
      case "tool_progress":
      case "tool_use_summary":
      case "prompt_suggestion":
      case "conversation_reset": {
        return;
      }
    }
    unknown(frame);
  }

  /** What the turn's frames said that bears on how it ended. */
  signs(interrupted: boolean): Signs {
    return {
      authFailed: this.#authFailed,
      overloaded: this.#overloaded,
      limited: this.#limited,
      interrupted,
      answered: this.#reply?.state === "ended" ? this.#texts.lastText(this.#reply.id) : null,
      lastText: this.#texts.lastText(),
    };
  }

  /** Whether the turn compacted the conversation. */
  get compacted(): boolean {
    return this.#compactions > 0;
  }

  #stream(frame: SDKPartialAssistantMessage): void {
    const { event } = frame;
    this.#texts.stream(event);
    if (event.type === "message_start") {
      this.#reply = { id: event.message.id, state: "open" };
      this.#meter.start(event.message.id, event.message.usage);
      this.#emit({ type: "usage", usage: this.#meter.used() });
    } else if (event.type === "content_block_start" && event.content_block.type === "tool_use") {
      if (this.#reply !== null) {
        this.#reply.state = "disqualified";
      }
    } else if (event.type === "message_delta") {
      this.#meter.delta(event.usage);
      this.#emit({ type: "usage", usage: this.#meter.used() });
      const stop = event.delta.stop_reason;
      if (stop !== null && this.#reply !== null && this.#reply.state !== "disqualified") {
        this.#reply.state = stop === "end_turn" ? "ended" : "open";
      }
    }
  }

  #assistant(frame: SDKAssistantMessage): void {
    this.#sign(frame.error);
    const { message } = frame;
    if (message.model === SYNTHETIC) {
      this.#reply = null;
      const said = message.content.flatMap((block) => block.type === "text" ? [block.text] : []);
      this.#notice(frame.error === undefined ? "info" : "error", said.join("\n"));
      return;
    }
    this.#texts.snapshot(message);
    let hasTools = false;
    for (const block of message.content) {
      if (block.type === "tool_use") {
        hasTools = true;
        this.#steps.start(block.id, { name: block.name, input: block.input });
      }
    }
    let reply = this.#reply;
    if (reply?.id !== message.id) {
      reply = { id: message.id, state: "open" };
      this.#reply = reply;
    }
    if (frame.error !== undefined || hasTools) {
      reply.state = "disqualified";
    } else if (message.stop_reason === "end_turn" && reply.state !== "disqualified") {
      reply.state = "ended";
    }
  }

  #user(frame: SDKUserMessage | SDKUserMessageReplay): void {
    if ("isReplay" in frame) {
      return;
    }
    this.#reply = null;
    const { content } = frame.message;
    if (typeof content === "string") {
      return;
    }
    settleResults(this.#steps, content, frame.tool_use_result);
  }

  #system(frame: System): void {
    switch (frame.subtype) {
      case "status": {
        this.#status(frame);
        return;
      }
      case "compact_boundary": {
        this.#boundary(frame);
        return;
      }
      case "api_retry": {
        if (!this.#retried) {
          this.#retried = true;
          this.#notice("warning", frame.error_status === null ? UNREACHABLE : RETRYING);
        }
        return;
      }
      case "model_refusal_fallback":
      case "model_refusal_no_fallback": {
        this.#notice("warning", frame.content);
        return;
      }
      case "local_command_output": {
        this.#notice("info", frame.content);
        return;
      }
      case "informational": {
        if (frame.level === "warning" || frame.level === "notice") {
          this.#notice(frame.level === "warning" ? "warning" : "info", frame.content);
        }
        return;
      }
      case "permission_denied": {
        this.toolDeclined(frame.tool_use_id);
        return;
      }
      case "session_writes_lost": {
        this.#notice("error", UNSAVED);
        return;
      }
      case "init":
      case "control_request_progress":
      case "hook_started":
      case "hook_progress":
      case "hook_response":
      case "plugin_install":
      case "task_started":
      case "task_updated":
      case "task_progress":
      case "task_notification":
      case "background_tasks_changed":
      case "thinking_tokens":
      case "session_state_changed":
      case "worker_shutting_down":
      case "commands_changed":
      case "notification":
      case "files_persisted":
      case "memory_recall":
      case "elicitation_complete":
      case "mirror_error": {
        return;
      }
    }
    unknownSystem(frame);
  }

  #status(frame: SDKStatusMessage): void {
    if (frame.status === "compacting") {
      this.#compacting();
      return;
    }
    if (frame.compact_result === undefined) {
      return;
    }
    this.#compacted(frame.compact_result === "success" ? "completed" : "failed");
    if (frame.compact_result === "failed" && frame.compact_error !== undefined) {
      this.#notice("error", frame.compact_error);
    }
  }

  #compacting(): Compaction {
    if (this.#compaction?.open === true) {
      return this.#compaction;
    }
    this.#compactions += 1;
    const compaction: Compaction = {
      key: `${this.#turn}:compaction:${String(this.#compactions)}`,
      body: {
        kind: "compaction",
        payload: { trigger: this.#compact ? "manual" : "auto", before: null, after: null },
      },
      open: true,
    };
    this.#compaction = compaction;
    const { key, body } = compaction;
    this.#emit({ type: "item.started", key, item: body });
    return compaction;
  }

  /** Ends the open compaction with `status`. */
  #compacted(status: Item["status"]): void {
    const compaction = this.#compaction;
    if (compaction?.open !== true) {
      return;
    }
    compaction.open = false;
    this.#emit({ type: "item.updated", key: compaction.key, item: compaction.body, status });
  }

  /** The boundary a compaction leaves, with what the context held before and after. */
  #boundary(frame: SDKCompactBoundaryMessage): void {
    const meta = frame.compact_metadata;
    const compaction = this.#compaction ?? this.#compacting();
    compaction.open = false;
    compaction.body = {
      kind: "compaction",
      payload: { trigger: meta.trigger, before: meta.pre_tokens, after: meta.post_tokens ?? null },
    };
    const { key, body } = compaction;
    this.#emit({ type: "item.updated", key, item: body, status: "completed" });
    if (meta.post_tokens !== undefined) {
      this.#meter.compacted(meta.post_tokens);
      this.#emit({ type: "usage", usage: this.#meter.used() });
    }
  }

  #rateLimit(frame: SDKRateLimitEvent): void {
    const info = frame.rate_limit_info;
    const model = this.#replied === null ? null : modelName(this.#replied, this.#models);
    this.#emit({ type: "limits", limits: accountLimits(info, this.#account, model) });
    const overage = info.overageStatus === "allowed" || info.overageStatus === "allowed_warning";
    if (info.status !== "rejected" || overage) {
      return;
    }
    const resets = info.resetsAt;
    const retryAt = resets === undefined ? null : new Date(resets * 1000).toISOString();
    if (this.#limited === null) {
      this.#notice("warning", LIMITED);
    }
    this.#limited = { retryAt };
  }

  #sign(error: SDKAssistantMessage["error"]): void {
    if (error === "authentication_failed") {
      this.#authFailed = true;
    } else if (error === "overloaded") {
      this.#overloaded = true;
    } else if (error === "rate_limit") {
      this.#limited ??= { retryAt: null };
    }
  }

  #notice(level: NoticeLevel, text: string): void {
    if (text.trim() !== "") {
      this.#emit({ type: "notice", level, text });
    }
  }
}

/** The model a frame says replied: a reply's as it starts, or as a snapshot of it says. */
function replied(frame: SDKMessage): string | null {
  if (frame.type === "stream_event") {
    return frame.event.type === "message_start" ? frame.event.message.model : null;
  }
  return frame.type === "assistant" && frame.message.model !== SYNTHETIC
    ? frame.message.model
    : null;
}

/** A frame of a type outside the SDK's union, as arrive at runtime: logged and dropped. */
function unknown(frame: { readonly type: string }): void {
  log.debug(`Dropped a frame of type ${frame.type}.`);
}

function unknownSystem(frame: { readonly subtype: string }): void {
  log.debug(`Dropped a system frame of subtype ${frame.subtype}.`);
}
