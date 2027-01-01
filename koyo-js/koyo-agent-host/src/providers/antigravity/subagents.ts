import type { AntigravityProfileConfig } from "../../protocol/methods";
import type { Item } from "../../protocol/model";
import type { Artifact } from "../../protocol/swarm";
import { toolNameOf } from "../acp/mapping";
import type { ToolCallPayload } from "../acp/schema";
import type { AcpSessionObserver } from "../acp/session";
import type { Outcome, SessionSink } from "../provider";
import { fieldsOf, firstLine, text } from "../shared/bounds";
import type { Env } from "../shared/environment";
import { AgentRegistry, type TrackedAgent } from "./agents";
import { ArtifactTracker } from "./artifacts";
import { antigravityAppDataDir, antigravityBrainDir } from "./environment";
import { OrchestratorTracker, stepsFromRawInput } from "./orchestrator";
import { SubagentReconciler } from "./subagent-files";
import {
  handleInvokeSubagent,
  handleManageSubagents,
  handleSendMessage,
  handleWorkflow,
  type ToolHandlerContext,
} from "./subagent-tools";
import { type LocalSwarm, readLocalSwarm } from "./swarm";
import { SwarmSync } from "./swarm-sync";
import { canonicalToolName } from "./tools";
import { TranscriptTailer } from "./transcript";

const WATCH_POLL_MS = 1_000;

/**
 * Observes Antigravity ACP sessions to project `invoke_subagent`, `manage_subagents`,
 * `send_message`, `run_workflow`, `schedule`, `update_steps`, Orchestrator handoffs, and
 * `/swarm` workers into Koyo's native events, tailing each child's `transcript_full.jsonl`.
 */
export class AntigravityObserver implements AcpSessionObserver {
  readonly #sink: SessionSink;
  readonly #profile: () => AntigravityProfileConfig | null;
  readonly #registry: AgentRegistry;
  readonly #workflows = new Set<string>();
  readonly #artifacts = new ArtifactTracker();
  readonly #reconciler: SubagentReconciler;
  readonly #orchestrator: OrchestratorTracker;
  readonly #swarmSync: SwarmSync;
  readonly #toolCtx: ToolHandlerContext;
  #scheduledTasks = 0;
  #appDataDir: string | null = null;
  #sessionId: string | null = null;
  #lastArtifacts: Artifact[] = [];
  #watchTimer: Timer | undefined;
  #pollingSwarm: Promise<LocalSwarm | null> | null = null;
  #pollingSubagents: Promise<void> | null = null;
  #pollingArtifacts: Promise<Artifact[]> | null = null;
  #artifactsDirty = false;
  #disposed = false;

  constructor(sink: SessionSink, profile: () => AntigravityProfileConfig | null) {
    this.#sink = sink;
    this.#profile = profile;
    this.#registry = new AgentRegistry(sink);
    this.#orchestrator = new OrchestratorTracker({
      onPlan: (plan) => {
        this.#artifacts.setOrchestratorPlan(plan);
        this.#pollArtifactsNow();
      },
      onHydratedSteps: (steps) => {
        if (!this.#disposed && this.#sink.plan.current() === null) {
          this.#sink.plan.sync(steps);
        }
      },
      onState: (orchestrator) => {
        if (!this.#disposed) {
          this.#sink.event({ type: "orchestrator", orchestrator });
        }
      },
    });
    this.#reconciler = new SubagentReconciler({
      isDisposed: () => this.#disposed,
      getByConversation: (id) => this.#registry.byConversation(id),
      isSwarmConversation: (id) => this.#registry.isSwarm(id),
      unlinkedAgents: () => this.#registry.values(),
      activeWorkflow: () => [...this.#workflows].at(-1),
      spawnWorkflowChild: (workflow, entry) => {
        const agent = this.#registry.spawn(`wf:${entry.conversationId}`, {
          kind: "subagent",
          parentKey: workflow,
          subagent: {
            description: firstLine(entry.role ?? entry.typeName ?? "Workflow agent"),
            agentType: entry.typeName,
            prompt: "",
            model: null,
            effort: null,
          },
        });
        this.#attachConversation(agent, entry.conversationId, true);
      },
      attach: (agent, id) => {
        this.#attachConversation(agent, id, true);
      },
      killTracked: async (agent) => {
        await this.#killTracked(agent);
      },
    });
    this.#swarmSync = new SwarmSync({
      sink,
      registry: this.#registry,
      attach: (agent, id) => {
        this.#attachConversation(agent, id, false);
      },
      claim: (id) => {
        this.#reconciler.claim(id);
      },
    });
    this.#toolCtx = {
      registry: this.#registry,
      workflows: this.#workflows,
      reconciler: this.#reconciler,
      attach: (agent, id, finishOnIdle) => {
        this.#attachConversation(agent, id, finishOnIdle);
      },
      pollSubagents: () => {
        this.#pollSubagentsNow();
      },
      emitBackground: () => {
        this.#emitBackground();
      },
    };
  }

  onSession(sessionId: string, env: Env): void {
    this.#sessionId = sessionId;
    this.#appDataDir = antigravityAppDataDir(this.#profile(), env);
    this.#startWatch();
  }

  onModel(model: string | null): void {
    this.#orchestrator.noteModel(model);
  }

  onTool(call: ToolCallPayload, status: Item["status"]): boolean {
    const name = canonicalToolName(toolNameOf(call));
    if (name === "update_steps") {
      const steps = stepsFromRawInput(call.rawInput);
      if (steps.length > 0) {
        this.#sink.plan.sync(steps);
      }
      return true;
    }
    if (name === "exit_plan_mode") {
      const plan = text(fieldsOf(call.rawInput), "plan")?.trim() ?? "";
      if (plan !== "") {
        this.#orchestrator.noteExitPlan(call.toolCallId, plan);
      }
      return false;
    }
    if (name === "enter_plan_mode") {
      this.#orchestrator.noteEnterPlan();
      return false;
    }
    if (name === "invoke_subagent") {
      handleInvokeSubagent(this.#toolCtx, call, status);
      return true;
    }
    if (name === "manage_subagents") {
      handleManageSubagents(this.#toolCtx, call, status);
      return false;
    }
    if (name === "send_message") {
      handleSendMessage(this.#toolCtx, call);
      return false;
    }
    if (name === "run_workflow") {
      handleWorkflow(this.#toolCtx, call, status);
      return true;
    }
    if (name === "schedule") {
      if (status === "completed") {
        this.#scheduledTasks += 1;
        this.#emitBackground();
      }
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
    const agent = this.#registry.get(key);
    if (agent?.running === true) {
      this.#registry.finish(agent, "interrupted", agent.tailer?.summary ?? null);
    }
  }

  dispose(): void {
    this.#disposed = true;
    clearInterval(this.#watchTimer);
    this.#watchTimer = undefined;
    this.#registry.clear();
    this.#reconciler.clear();
    this.#workflows.clear();
    if (this.#scheduledTasks > 0) {
      this.#scheduledTasks = 0;
      this.#sink.event({ type: "background", tasks: 0 });
    }
  }

  /** Polls `.system_generated/swarm/` once; public for deterministic unit tests. */
  async pollSwarm(): Promise<LocalSwarm | null> {
    const brainDir = this.#brainDir();
    if (brainDir === null || this.#sessionId === null) {
      return null;
    }
    if (this.#pollingSwarm !== null) {
      await this.#pollingSwarm;
    }
    if (this.#isDisposed()) {
      return null;
    }
    const run = readLocalSwarm(brainDir, this.#sessionId).then((swarm) => {
      if (!this.#isDisposed() && swarm !== null) {
        this.#swarmSync.apply(swarm);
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

  /** Scans `.system_generated/subagents/*.json` once; public for deterministic unit tests. */
  async pollSubagents(): Promise<void> {
    const brainDir = this.#brainDir();
    if (brainDir === null) {
      return;
    }
    if (this.#pollingSubagents !== null) {
      await this.#pollingSubagents;
    }
    if (this.#isDisposed()) {
      return;
    }
    const run = this.#reconciler.scan(brainDir);
    this.#pollingSubagents = run;
    try {
      await run;
    } finally {
      if (this.#pollingSubagents === run) {
        this.#pollingSubagents = null;
      }
    }
  }

  /** Scans `<brainDir>` and tracked artifact paths once; deduplicates concurrent polls. */
  async pollArtifacts(): Promise<Artifact[]> {
    const brainDir = this.#brainDir();
    if (brainDir === null) {
      return [];
    }
    if (this.#pollingArtifacts !== null) {
      this.#artifactsDirty = true;
      return await this.#pollingArtifacts;
    }
    const run = this.#collectArtifacts(brainDir);
    this.#pollingArtifacts = run;
    try {
      return await run;
    } finally {
      if (this.#pollingArtifacts === run) {
        this.#pollingArtifacts = null;
      }
    }
  }

  async #collectArtifacts(brainDir: string): Promise<Artifact[]> {
    this.#artifactsDirty = false;
    const artifacts = await this.#artifacts.collect(brainDir);
    if (!this.#isDisposed() && !Bun.deepEquals(artifacts, this.#lastArtifacts)) {
      this.#lastArtifacts = artifacts;
      this.#sink.event({ type: "artifacts", artifacts });
    }
    return this.#shouldRerunArtifacts() ? await this.#collectArtifacts(brainDir) : artifacts;
  }

  #shouldRerunArtifacts(): boolean {
    return this.#artifactsDirty && !this.#disposed;
  }

  /** Polls parent `transcript_full.jsonl` once; public for unit tests. */
  async pollOrchestrator(): Promise<void> {
    const brainDir = this.#brainDir();
    if (brainDir !== null) {
      await this.#orchestrator.poll(brainDir);
    }
  }

  #brainDir(): string | null {
    return this.#isDisposed() || this.#appDataDir === null || this.#sessionId === null
      ? null
      : antigravityBrainDir(this.#appDataDir, this.#sessionId);
  }

  #attachConversation(agent: TrackedAgent, conversationId: string, finishOnIdle: boolean): void {
    this.#registry.trackConversation(conversationId, agent);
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
              this.#registry.idle(agent, summary);
            }
          }
        : undefined,
      onActive: finishOnIdle
        ? () => {
            if (!this.#disposed && !agent.running) {
              this.#registry.revive(agent, {
                description: agent.expectedRole ?? agent.key,
                agentType: agent.expectedType ?? agent.kind,
                prompt: "",
                model: agent.lastModel,
                effort: null,
              });
            }
          }
        : undefined,
    });
    agent.attach(conversationId, tailer);
  }

  #startWatch(): void {
    clearInterval(this.#watchTimer);
    this.#pollAll();
    this.#watchTimer = setInterval(() => {
      this.#pollAll();
    }, WATCH_POLL_MS);
  }

  async #killTracked(agent: TrackedAgent): Promise<void> {
    if (!agent.running) {
      return;
    }
    const done = agent.tailer === null ? null : await agent.tailer.finish();
    if (!this.#isDisposed() && this.#registry.get(agent.key)?.running === true) {
      agent.stop();
      const outcome: Outcome = done?.summary === undefined || done.summary === null
        ? "interrupted"
        : "completed";
      this.#registry.emitEnded(agent, outcome, done?.summary ?? null, done?.usage ?? null);
    }
  }

  #pollAll(): void {
    this.#pollSwarmNow();
    this.#pollSubagentsNow();
    this.#pollArtifactsNow();
    this.pollOrchestrator().catch(() => {});
  }

  #pollArtifactsNow(): void {
    this.pollArtifacts().catch(() => {});
  }

  #pollSwarmNow(): void {
    this.pollSwarm().catch(() => {});
  }

  #pollSubagentsNow(): void {
    this.pollSubagents().catch(() => {});
  }

  #isDisposed(): boolean {
    return this.#disposed;
  }

  #emitBackground(): void {
    this.#sink.event({ type: "background", tasks: this.#workflows.size + this.#scheduledTasks });
  }
}
