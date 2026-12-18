import type {
  CanUseTool,
  Options,
  PermissionMode,
  Query,
  SDKMessage,
  SDKSystemMessage,
  SDKUserMessage,
  SlashCommand,
} from "@anthropic-ai/claude-agent-sdk";

import { errorMessage, log } from "../../log";
import type { Place } from "../../place/place";
import { Queue } from "../../queue";
import {
  processFailure,
  type ProviderSession,
  type SessionChange,
  type SessionSink,
  type SessionSpec,
  type TurnInput,
} from "../provider";
import type { Env } from "../shared/environment";
import { carryAttachments } from "../shared/prompts";
import { Groups } from "../shared/spawn";
import type { Whose } from "../shared/whose";
import { answerTool, type Asking } from "./approvals";
import { models } from "./catalog";
import { apply, applying, type Opened, target } from "./changes";
import { Frames } from "./frames";
import { modeOf, sessionOptions } from "./options";
import { progressTools } from "./progress";
import { userMessage } from "./prompts";
import { Lifecycle, Turns } from "./turns";

/** What the driver uses of a query; the SDK's `Query` is one. */
export type Conversation = AsyncIterable<SDKMessage> & Pick<
  Query,
  | "interrupt"
  | "setPermissionMode"
  | "setModel"
  | "applyFlagSettings"
  | "stopTask"
  | "supportedCommands"
  | "initializationResult"
  | "rewindFiles"
  | "close"
>;

/** Starts a query, as the SDK's `query` does. */
export type Start = (params: {
  readonly prompt: string | AsyncIterable<SDKUserMessage>;
  readonly options: Options;
}) => Conversation;

/** Where and how a session's CLI runs, found when the session opens. */
export interface Launch {
  readonly executable: string;
  readonly env: Env;
  /** Whether the conversation has turns on disk to resume (T3 adapter pitfalls 9, 10). */
  readonly resumable: boolean;
  /** The variables the gateway gives, as a text to tell a change by. */
  readonly given: string;
  /** The account the gateway gives, which the CLI runs as and the limits it tells name. */
  readonly account: string | null;
}

export interface SessionDeps {
  /**
   * Where the session's folder is, which its CLI runs in and the files its messages name by path
   * are put in.
   */
  readonly place: Place;
  readonly launch: (spec: SessionSpec) => Promise<Launch>;
  /**
   * The variables a process started now is given, as `Launch.given` tells them, read before each
   * turn: when they aren't the ones the process was started with, the Claude account in use
   * switched, and the process restarts as it before the turn (docs/hosts.md 5.2, Tokens).
   */
  readonly given: () => string;
  readonly start: Start;
  /** Tells the catalog what slash commands the session's folder has. */
  readonly commands: (cwd: string, commands: readonly SlashCommand[]) => void;
  /** How long a stopped turn has to end before its process is closed. */
  readonly stopMs: number;
  /** Whose copy of Claude Code runs (docs/hosts.md 5.2), which a refused login is told by. */
  readonly whose: Whose;
}

/** How much of stderr is kept until the first frame. */
const STDERR_TAIL = 2048;
const FRESH = "The earlier conversation wasn't available, so Claude starts this one fresh.";
const NO_TURN = "No turn of this chat is running.";

export class ClaudeSession implements ProviderSession {
  readonly #sink: SessionSink;
  readonly #deps: SessionDeps;
  #prompts = new Queue<SDKUserMessage>();
  readonly #frames: Frames;
  readonly #turns: Turns;
  /** Resolves once the CLI started, or failed to. */
  readonly #opening: Promise<void>;
  #spec: SessionSpec;
  #chain: Promise<void> = Promise.resolve();
  #conversation: Conversation | undefined;
  #groups: Groups | undefined;
  #closing = false;
  #heard = false;
  #stderr = "";
  #listed = false;
  #stopping: Timer | undefined;
  /** Whether the conversation has turns, which a restarted process resumes. */
  #used: boolean;
  /** Whether a change failed half-way, so the process restarts before the next turn. */
  #stale = false;
  /** The variables the process was started with, as `Launch.given` tells them. */
  #given = "";
  /** What the process was opened with, which decides the modes it can move to. */
  #opened: Opened;
  /** The mode Claude's settings chose, when the session was opened with none. */
  #settled: PermissionMode | undefined;
  /** The mode in force, as the CLI last said. */
  #mode: PermissionMode | undefined;

  constructor(spec: SessionSpec, sink: SessionSink, deps: SessionDeps) {
    this.#spec = spec;
    this.#opened = { plan: spec.plan, mode: spec.permission };
    this.#used = spec.resume;
    this.#sink = sink;
    this.#deps = deps;
    this.#frames = new Frames((event) => {
      sink.event(event);
    }, deps.stopMs, deps.whose);
    this.#turns = new Turns((event) => {
      if (event.type === "turn.started") {
        this.#spec = { ...this.#spec, resumeAt: null };
      }
      sink.event(event);
    }, this.#frames, () => {
      clearTimeout(this.#stopping);
    });
    this.#opening = this.#open(spec.resume);
  }

  start(turn: TurnInput): void {
    if (this.#turns.running) {
      throw new Error("A turn of this session is running already.");
    }
    const { promptId } = turn;
    this.#turns.start(promptId, turn.compact);
    this.#then(async () => {
      await this.#opening;
      const why = this.#restartFor();
      if (why !== null) {
        await this.#restart(why);
      }
      const conversation = this.#conversation;
      if (conversation === undefined || !this.#turns.runs(promptId)) {
        return;
      }
      await this.#leavePlan(conversation);
      await carryAttachments(this.#deps.place, turn, true);
      const message = await userMessage(turn);
      if (this.#turns.runs(promptId)) {
        this.#turns.sent(promptId);
        this.#used = true;
        this.#prompts.push(message);
      }
    }, (error) => {
      log.warn("A turn's prompt couldn't be sent", error);
      this.#turns.fail(promptId, processFailure(errorMessage(error)));
    });
  }

  steer(turn: TurnInput): boolean {
    if (!this.#turns.steer(turn.promptId)) {
      return false;
    }
    this.#then(async () => {
      await carryAttachments(this.#deps.place, turn, true);
      this.#prompts.push(await userMessage(turn, "next"));
    }, (error) => {
      log.warn("A message couldn't join the turn", error);
      this.#turns.unsteer(turn.promptId);
    });
    return true;
  }

  /**
   * Stops the turn. Claude's process is closed when Claude doesn't stop in time or a message of
   * the stopped turn's is still queued, which would otherwise run, unless a subagent or a task
   * runs beside the turn: ending the process would end it, so the queued message runs as a turn
   * of its own, and a turn that won't stop is the person's to force. The SDK's
   * `cancel_async_message`, which would drop the message alone, isn't a method of its `Query`.
   */
  async interrupt(): Promise<void> {
    const prompts = new Set(this.#turns.prompts());
    const conversation = this.#conversation;
    if (!this.#turns.interrupt() || conversation === undefined) {
      return;
    }
    clearTimeout(this.#stopping);
    this.#stopping = setTimeout(() => {
      this.#endUnlessBeside("Claude didn't stop its turn in time");
    }, this.#deps.stopMs);
    const receipt = await conversation.interrupt();
    if (receipt?.still_queued.some((id) => prompts.has(id)) === true) {
      this.#endUnlessBeside("A stopped turn's message was still queued");
    }
  }

  /** Closes Claude's process for `why`, unless a subagent or a task runs beside the turn. */
  #endUnlessBeside(why: string): void {
    if (this.#frames.runsBeside()) {
      log.info(`${why}; Claude's process is kept for what runs beside the turn.`);
      return;
    }
    log.info(`${why}; Claude's process is closed.`);
    this.#end();
  }

  stopSubagent(key: string): void {
    const conversation = this.#conversation;
    this.#frames.subagents.stop(key, async (taskId) => await conversation?.stopTask(taskId));
  }

  configure(change: SessionChange): "applied" | "reopen" {
    const next: SessionSpec = { ...this.#spec, ...change };
    const conversation = this.#conversation;
    if (conversation === undefined || this.#stale) {
      this.#spec = next;
      return "applied";
    }
    const asked = applying(change, next, target(next, this.#opened, this.#settled));
    if (asked === undefined) {
      return "reopen";
    }
    this.#spec = next;
    this.#then(async () => {
      await apply(conversation, asked);
      this.#mode = asked.mode ?? this.#mode;
    }, (error) => {
      log.warn("Claude's session didn't take a settings change; it restarts before the next turn",
        error);
      this.#stale = true;
    });
    return "applied";
  }

  kill(): void {
    this.#closing = true;
    this.#prompts.end();
    this.#groups?.kill();
    this.#conversation?.close();
  }

  async close(): Promise<void> {
    this.#closing = true;
    this.#prompts.end();
    this.#conversation?.close();
    await this.#groups?.terminate();
  }

  /** Starts the CLI, resuming the conversation when it has turns; a failure ends the session. */
  async #open(resume: boolean): Promise<void> {
    try {
      await this.#launch(resume);
    } catch (error) {
      log.warn("Claude's session didn't open", error);
      this.#ended(errorMessage(error));
    }
  }

  async #launch(resume: boolean): Promise<void> {
    const launch = await this.#deps.launch({ ...this.#spec, resume });
    if (this.#closing) {
      return;
    }
    const spec = this.#spec;
    this.#opened = { plan: spec.plan, mode: spec.permission };
    this.#given = launch.given;
    this.#frames.launched(launch.account);
    if (resume && !launch.resumable) {
      this.#sink.event({ type: "notice", level: "warning", text: FRESH });
    }
    const groups = new Groups(this.#deps.place, "Claude's session", (text) => {
      this.#heardStderr(text);
    });
    this.#groups = groups;
    const options = sessionOptions(spec, {
      executable: launch.executable,
      env: launch.env,
      cwd: spec.cwd,
      spawn: groups.spawn,
    }, {
      resume: resume && launch.resumable,
      canUseTool: this.#canUseTool,
      progress: spec.progress ? progressTools(this.#sink.plan) : null,
    });
    const conversation = this.#deps.start({ prompt: this.#prompts, options });
    this.#conversation = conversation;
    conversation.initializationResult().then((init) => {
      this.#frames.listed(models(init.models));
    }, (error: unknown) => {
      log.warn("Claude's models couldn't be read", error);
    });
    this.#read(conversation).catch((error: unknown) => {
      log.error("Reading Claude's session failed", error);
    });
  }

  /**
   * Why the process restarts before a turn: it failed to take a change, or the Claude account in
   * use switched since it started; `null` when it runs on. A turn under way is never cut for
   * either: it finishes in the process it began in.
   */
  #restartFor(): string | null {
    if (this.#stale) {
      return "Claude's process didn't take a settings change";
    }
    if (this.#conversation === undefined) {
      return null;
    }
    const switched = this.#deps.given() !== this.#given;
    return switched ? "The Claude account in use switched since Claude's process started" : null;
  }

  /** Ends the process for `why`, and starts one with the chat's settings, as the account in use. */
  async #restart(why: string): Promise<void> {
    this.#stale = false;
    log.info(`${why}: it restarts, resumed, with the chat's settings.`);
    const conversation = this.#conversation;
    const groups = this.#groups;
    this.#conversation = undefined;
    this.#groups = undefined;
    this.#prompts.end();
    this.#prompts = new Queue();
    conversation?.close();
    await groups?.terminate();
    this.#heard = false;
    this.#stderr = "";
    this.#settled = undefined;
    await this.#open(this.#used);
  }

  async #read(conversation: Conversation): Promise<void> {
    let why: string | null = null;
    try {
      for await (const frame of conversation) {
        this.#heard = true;
        this.#frame(frame);
      }
    } catch (error) {
      why = this.#closing ? null : this.#why(error);
    }
    if (conversation !== this.#conversation) {
      log.debug("A process Claude's session restarted away from ended.");
      this.#frames.background.reset();
      return;
    }
    if (why === null && !this.#heard && !this.#closing && this.#stderr.trim() !== "") {
      why = this.#stderr.trim();
    }
    this.#ended(why);
  }

  #frame(frame: SDKMessage): void {
    try {
      const { type }: { readonly type: string } = frame;
      const lifecycle = type === "command_lifecycle" ? Lifecycle.safeParse(frame) : undefined;
      if (lifecycle?.success === true) {
        this.#turns.lifecycle(lifecycle.data);
        return;
      }
      if (frame.type === "system" && frame.subtype === "init") {
        this.#init(frame);
      } else if (frame.type === "system" && frame.subtype === "status") {
        this.#mode = frame.permissionMode ?? this.#mode;
      }
      this.#turns.frame(frame);
    } catch (error) {
      log.error("A frame of Claude's couldn't be read", error);
    }
  }

  /** The CLI says, each turn, what the session runs with. */
  #init(frame: SDKSystemMessage): void {
    this.#mode = frame.permissionMode;
    if (!this.#opened.plan && this.#opened.mode === null) {
      this.#settled ??= frame.permissionMode;
    }
    this.#frames.init(frame);
    this.#sink.event({ type: "session.ready", mode: modeOf(this.#mode), model: frame.model });
    const conversation = this.#conversation;
    if (!this.#listed && conversation !== undefined) {
      this.#listed = true;
      const { cwd } = this.#spec;
      conversation.supportedCommands().then((commands) => {
        this.#deps.commands(cwd, commands);
      }, (error: unknown) => {
        log.warn("Claude's slash commands couldn't be read", error);
      });
    }
  }

  /** The process ended, or never started. */
  #ended(error: string | null): void {
    clearTimeout(this.#stopping);
    this.#conversation = undefined;
    this.#prompts.end();
    this.#turns.abandon();
    this.#sink.event({ type: "session.ended", error });
  }

  /** Closes the process, whose end the actor hears as the session's. */
  #end(): void {
    this.close().catch((error: unknown) => {
      log.warn("Ending Claude's process failed", error);
    });
  }

  /**
   * A denied ExitPlanMode leaves the CLI in plan mode; a turn out of plan mode restores the
   * chat's mode first (T3 adapter pitfall 11).
   */
  async #leavePlan(conversation: Conversation): Promise<void> {
    if (this.#spec.plan || this.#mode !== "plan") {
      return;
    }
    const mode = target(this.#spec, this.#opened, this.#settled) ?? "default";
    try {
      await conversation.setPermissionMode(mode);
      this.#mode = mode;
    } catch (error) {
      log.warn("Claude's session didn't leave plan mode", error);
    }
  }

  readonly #canUseTool: CanUseTool = async (name, input, request) => {
    if (request.agentID !== undefined) {
      const asking = this.#frames.subagents.asking(request.agentID, this.#sink);
      return await answerTool(asking, name, input, request);
    }
    return this.#turns.permission()
      ? await answerTool(this.#asking, name, input, request)
      : { behavior: "deny", message: NO_TURN };
  };

  readonly #asking: Asking = {
    ask: async (payload, signal) => await this.#sink.ask(payload, signal, false),
    event: (event) => {
      this.#sink.event(event);
    },
    started: (toolUseId, name, input, kept) => {
      this.#frames.toolStarted(toolUseId, name, input, kept);
    },
    declined: (toolUseId) => {
      this.#frames.toolDeclined(toolUseId);
    },
  };

  #heardStderr(text: string): void {
    if (!this.#heard) {
      this.#stderr = `${this.#stderr}${text}`.slice(-STDERR_TAIL);
    }
  }

  /** What went wrong, with what the CLI said on stderr before it said anything else. */
  #why(caught: unknown): string {
    const message = errorMessage(caught);
    const said = this.#heard ? "" : this.#stderr.trim();
    return said === "" ? message : `${message}\n${said}`;
  }

  #then(work: () => Promise<void>, failed: (error: unknown) => void): void {
    this.#chain = this.#chain.then(work).catch(failed);
  }
}
