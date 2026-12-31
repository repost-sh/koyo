import type { AntigravityProfileConfig } from "../../protocol/methods";
import type { Item } from "../../protocol/model";
import type { Artifact, Swarm } from "../../protocol/swarm";
import { toolNameOf } from "../acp/mapping";
import type { ToolCallPayload } from "../acp/schema";
import type { AcpSessionObserver } from "../acp/session";
import type { Outcome, SessionSink, SubagentStart } from "../provider";
import { fieldsOf, firstLine, head, text } from "../shared/bounds";
import type { Env } from "../shared/environment";
import {
  type AgentKind,
  canonicalToolName,
  extractConversationId,
  isTerminalStatus,
  outcomeOf,
  outputText,
  subagentStartFrom,
  TrackedAgent,
} from "./agents";
import { ArtifactTracker } from "./artifacts";
import { antigravityAppDataDir, antigravityBrainDir } from "./environment";
import { type LocalSwarm, type LocalSwarmMember, readLocalSwarm } from "./swarm";
import { TranscriptTailer } from "./transcript";

const SWARM_POLL_MS = 1_000;
const SUMMARY_BOUND = 4 * 1024;

/**
 * Observes Antigravity ACP sessions to project `invoke_subagent`, `manage_subagents`,
 * `send_message`, `run_workflow`, `schedule`, and `/swarm` workers into Koyo's native
 * `SubagentEvent` and `background` task indicators, tailing each child's `transcript_full.jsonl`.
 */
export class AntigravityObserver implements AcpSessionObserver {
  readonly #sink: SessionSink;
  readonly #profile: () => AntigravityProfileConfig | null;
  readonly #agents = new Map<string, TrackedAgent>();
  readonly #byConversation = new Map<string, TrackedAgent>();
  readonly #workflows = new Set<string>();
  readonly #artifacts = new ArtifactTracker();
  #scheduledTasks = 0;
  #appDataDir: string | null = null;
  #sessionId: string | null = null;
  #lastSwarm: Swarm | null = null;
  #lastArtifacts: Artifact[] = [];
  #swarmTimer: Timer | undefined;
  #pollingSwarm: Promise<LocalSwarm | null> | null = null;
  #disposed = false;

  constructor(sink: SessionSink, profile: () => AntigravityProfileConfig | null) {
    this.#sink = sink;
    this.#profile = profile;
  }

  onSession(sessionId: string, env: Env): void {
    this.#sessionId = sessionId;
    this.#appDataDir = antigravityAppDataDir(this.#profile(), env);
    this.#startSwarmWatch();
  }

  onTool(call: ToolCallPayload, status: Item["status"]): boolean {
    const name = canonicalToolName(toolNameOf(call));
    if (name === "invoke_subagent") {
      this.#handleInvokeSubagent(call, status);
      return true;
    }
    if (name === "manage_subagents") {
      this.#handleManageSubagents(call, status);
      return false;
    }
    if (name === "send_message") {
      this.#handleSendMessage(call);
      return false;
    }
    if (name === "run_workflow") {
      this.#handleWorkflow(call, status);
      return true;
    }
    if (name === "schedule") {
      this.#handleSchedule(status);
      return false;
    }
    if (name === "swarm") {
      this.#pollSwarmNow();
      return false;
    }
    if (this.#artifacts.noteTool(call) && status === "completed") {
      this.#pollArtifactsNow();
    }
    return false;
  }

  stopSubagent(key: string): void {
    const agent = this.#agents.get(key);
    if (agent?.running === true) {
      this.#finish(agent, "interrupted", agent.tailer?.summary ?? null);
    }
  }

  dispose(): void {
    this.#disposed = true;
    clearInterval(this.#swarmTimer);
    this.#swarmTimer = undefined;
    for (const agent of this.#agents.values()) {
      agent.stop();
    }
    this.#agents.clear();
    this.#byConversation.clear();
    this.#workflows.clear();
    if (this.#scheduledTasks > 0) {
      this.#scheduledTasks = 0;
      this.#sink.event({ type: "background", tasks: 0 });
    }
  }

  /** Polls the session's `.system_generated/swarm/` files once; public for unit tests. */
  async pollSwarm(): Promise<LocalSwarm | null> {
    if (this.#disposed || this.#appDataDir === null || this.#sessionId === null) {
      return null;
    }
    if (this.#pollingSwarm !== null) {
      await this.#pollingSwarm;
    }
    if (this.#isDisposed()) {
      return null;
    }
    const brainDir = antigravityBrainDir(this.#appDataDir, this.#sessionId);
    const sessionId = this.#sessionId;
    const run = readLocalSwarm(brainDir, sessionId).then((swarm) => {
      if (!this.#isDisposed() && swarm !== null) {
        this.#syncSwarm(swarm);
        this.#emitSwarm(swarm);
      }
      return swarm;
    });
    this.#pollingSwarm = run;
    try {
      return await run;
    } finally {
      if (this.#pollingSwarm === run) {
        this.#pollingSwarm = null;
      }
    }
  }

  /** Scans `<brainDir>` and tracked artifact paths once; public for unit tests. */
  async pollArtifacts(): Promise<Artifact[]> {
    if (this.#isDisposed() || this.#appDataDir === null || this.#sessionId === null) {
      return [];
    }
    const brainDir = antigravityBrainDir(this.#appDataDir, this.#sessionId);
    const artifacts = await this.#artifacts.collect(brainDir);
    if (!this.#isDisposed() && !Bun.deepEquals(artifacts, this.#lastArtifacts)) {
      this.#lastArtifacts = artifacts;
      this.#sink.event({ type: "artifacts", artifacts });
    }
    return artifacts;
  }

  #handleInvokeSubagent(call: ToolCallPayload, status: Item["status"]): void {
    const key = call.toolCallId;
    const agent = this.#agents.get(key) ?? this.#spawn(key, "subagent", subagentStartFrom(call));
    const conversationId = extractConversationId(call);
    if (conversationId !== null && agent.conversationId === null) {
      this.#attachConversation(agent, conversationId, true);
    }
    if (status === "failed" || status === "declined" || status === "interrupted") {
      this.#finish(agent, outcomeOf(status), outputText(call));
    } else if (status === "completed" && agent.conversationId === null) {
      this.#finish(agent, "completed", outputText(call));
    }
  }

  #handleManageSubagents(call: ToolCallPayload, status: Item["status"]): void {
    if (status !== "completed") {
      return;
    }
    const fields = fieldsOf(call.rawInput);
    const action = text(fields, "Action");
    if (action === "kill_all") {
      for (const agent of this.#agents.values()) {
        if (agent.kind === "subagent" && agent.running) {
          this.#finish(agent, "interrupted", agent.tailer?.summary ?? null);
        }
      }
      return;
    }
    if (action === "kill" && Array.isArray(fields["ConversationIds"])) {
      for (const entry of fields["ConversationIds"]) {
        if (typeof entry === "string") {
          const target = this.#byConversation.get(entry);
          if (target?.running === true) {
            this.#finish(target, "interrupted", target.tailer?.summary ?? null);
          }
        }
      }
    }
  }

  #handleSendMessage(call: ToolCallPayload): void {
    const fields = fieldsOf(call.rawInput);
    const recipient = text(fields, "Recipient");
    const message = text(fields, "Message") ?? "";
    if (recipient === undefined) {
      return;
    }
    const target = this.#byConversation.get(recipient);
    if (target === undefined || target.running) {
      return;
    }
    target.revive();
    this.#sink.event({
      type: "subagent.started",
      key: target.key,
      parentKey: null,
      subagent: {
        description: target.key,
        agentType: target.kind,
        prompt: message,
        model: target.lastModel,
        effort: null,
      },
    });
    if (target.conversationId !== null) {
      this.#attachConversation(target, target.conversationId, target.kind === "subagent");
    }
  }

  #handleWorkflow(call: ToolCallPayload, status: Item["status"]): void {
    const key = call.toolCallId;
    const fields = fieldsOf(call.rawInput);
    let agent = this.#agents.get(key);
    if (agent === undefined) {
      const description = text(fields, "Description") ?? text(fields, "ScriptPath") ?? "Workflow";
      agent = this.#spawn(key, "workflow", {
        description: firstLine(description),
        agentType: "workflow",
        prompt: text(fields, "Description") ?? "",
        model: null,
        effort: null,
      });
      this.#workflows.add(key);
      this.#emitBackground();
    }
    if (isTerminalStatus(status)) {
      this.#workflows.delete(key);
      this.#emitBackground();
      this.#finish(agent, outcomeOf(status), outputText(call));
    }
  }

  #handleSchedule(status: Item["status"]): void {
    if (status === "completed") {
      this.#scheduledTasks += 1;
      this.#emitBackground();
    }
  }

  #syncSwarm(swarm: LocalSwarm): void {
    for (const member of swarm.members) {
      if (member.name === "coordinator" || member.role === "coordinator") {
        continue;
      }
      const key = `swarm:${member.name}`;
      const existing = this.#agents.get(key);
      if (existing === undefined) {
        this.#spawnSwarmMember(key, member);
      } else {
        this.#updateSwarmMember(existing, member);
      }
    }
  }

  #spawnSwarmMember(key: string, member: LocalSwarmMember): void {
    const agent = this.#spawn(key, "swarm", swarmSubagentStart(member));
    if (member.state !== "working") {
      if (member.conversationId !== null) {
        this.#byConversation.set(member.conversationId, agent);
        agent.attach(member.conversationId, null);
      }
      this.#finish(agent, "completed", null);
      return;
    }
    if (member.conversationId !== null) {
      this.#attachConversation(agent, member.conversationId, false);
    }
  }

  #updateSwarmMember(agent: TrackedAgent, member: LocalSwarmMember): void {
    if (member.state !== "working") {
      if (agent.running) {
        this.#finish(agent, "completed", agent.tailer?.summary ?? null);
      }
      return;
    }
    if (!agent.running) {
      agent.revive();
      this.#sink.event({
        type: "subagent.started",
        key: agent.key,
        parentKey: null,
        subagent: swarmSubagentStart(member),
      });
      if (member.conversationId !== null) {
        this.#attachConversation(agent, member.conversationId, false);
      }
      return;
    }
    const taskLine = member.task === null ? null : firstLine(member.task);
    const progress = taskLine === null ? "Working" : `Working · ${taskLine}`;
    const nextModel = member.model === null || member.model === agent.lastModel
      ? null
      : member.model;
    const progressChanged = progress !== agent.lastProgress;
    if (nextModel !== null || progressChanged) {
      agent.note(nextModel, progress);
      this.#sink.event({
        type: "subagent.changed",
        key: agent.key,
        change: {
          ...(nextModel === null ? {} : { model: nextModel }),
          ...(progressChanged ? { progress } : {}),
        },
      });
    }
  }

  #spawn(key: string, kind: AgentKind, subagent: SubagentStart): TrackedAgent {
    const agent = new TrackedAgent(key, kind, subagent.model);
    this.#agents.set(key, agent);
    this.#sink.event({ type: "subagent.started", key, parentKey: null, subagent });
    return agent;
  }

  #attachConversation(agent: TrackedAgent, conversationId: string, finishOnIdle: boolean): void {
    this.#byConversation.set(conversationId, agent);
    if (this.#appDataDir === null || agent.tailer !== null) {
      agent.attach(conversationId, null);
      return;
    }
    const brainDir = antigravityBrainDir(this.#appDataDir, conversationId);
    const tailer = new TranscriptTailer(agent.key, brainDir, {
      emit: (event) => {
        if (!this.#disposed && agent.running) {
          this.#sink.event(event);
        }
      },
      onIdle: finishOnIdle
        ? (summary) => {
            if (!this.#disposed && agent.running) {
              this.#finish(agent, "completed", summary);
            }
          }
        : undefined,
    });
    agent.attach(conversationId, tailer);
  }

  #finish(agent: TrackedAgent, outcome: Outcome, rawSummary: string | null): void {
    if (!agent.running) {
      return;
    }
    const { summary: tailSummary, usage } = agent.stop();
    const summary = rawSummary === null || rawSummary.trim() === ""
      ? tailSummary
      : head(rawSummary.trim(), SUMMARY_BOUND);
    this.#sink.event({
      type: "subagent.ended",
      key: agent.key,
      outcome,
      summary,
      usage: usage !== null && (usage.tokens > 0 || usage.tools > 0) ? usage : null,
    });
  }

  #startSwarmWatch(): void {
    clearInterval(this.#swarmTimer);
    this.#pollSwarmNow();
    this.#pollArtifactsNow();
    this.#swarmTimer = setInterval(() => {
      this.#pollSwarmNow();
      this.#pollArtifactsNow();
    }, SWARM_POLL_MS);
  }

  #pollSwarmNow(): void {
    this.pollSwarm().catch(() => {});
  }

  #pollArtifactsNow(): void {
    this.pollArtifacts().catch(() => {});
  }

  #emitSwarm(local: LocalSwarm): void {
    const swarm: Swarm = {
      ...local,
      members: local.members.map(({ conversationId: _conversationId, ...member }) => member),
    };
    if (!Bun.deepEquals(swarm, this.#lastSwarm)) {
      this.#lastSwarm = swarm;
      this.#sink.event({ type: "swarm", swarm });
    }
  }

  #isDisposed(): boolean {
    return this.#disposed;
  }

  #emitBackground(): void {
    this.#sink.event({ type: "background", tasks: this.#workflows.size + this.#scheduledTasks });
  }
}

function swarmSubagentStart(member: LocalSwarmMember): SubagentStart {
  return {
    description: member.task === null ? member.name : `${member.name} · ${firstLine(member.task)}`,
    agentType: member.workspace === null || member.workspace === "inherit"
      ? "swarm"
      : `swarm:${member.workspace}`,
    prompt: member.task ?? "",
    model: member.model,
    effort: null,
  };
}
