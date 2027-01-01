import type { Swarm } from "../../protocol/swarm";
import type { SessionSink, SubagentStart } from "../provider";
import { firstLine } from "../shared/bounds";
import type { AgentRegistry, TrackedAgent } from "./agents";
import type { LocalSwarm, LocalSwarmMember } from "./swarm";

/** Host hooks passed to `SwarmSync` so swarm worker tracking shares `AgentRegistry`. */
export interface SwarmSyncHooks {
  readonly sink: SessionSink;
  readonly registry: AgentRegistry;
  readonly attach: (agent: TrackedAgent, conversationId: string) => void;
  readonly claim: (conversationId: string) => void;
}

/** Projects polled `LocalSwarm` snapshots into Koyo subagent events and `swarm` thread updates. */
export class SwarmSync {
  readonly #hooks: SwarmSyncHooks;
  #lastSwarm: Swarm | null = null;

  constructor(hooks: SwarmSyncHooks) {
    this.#hooks = hooks;
  }

  /** Reconciles all swarm members and emits a new wire `Swarm` snapshot if changed. */
  apply(local: LocalSwarm): void {
    const { registry } = this.#hooks;
    for (const member of local.members) {
      if (member.conversationId !== null) {
        registry.noteSwarm(member.conversationId);
        this.#hooks.claim(member.conversationId);
      }
      if (member.name === "coordinator" || member.role === "coordinator") {
        continue;
      }
      const key = `swarm:${member.name}`;
      const existing = registry.get(key);
      if (existing === undefined) {
        this.#spawnMember(key, member);
      } else {
        this.#updateMember(existing, member);
      }
    }
    const swarm: Swarm = {
      ...local,
      members: local.members.map(({ conversationId: _conversationId, ...member }) => member),
    };
    if (!Bun.deepEquals(swarm, this.#lastSwarm)) {
      this.#lastSwarm = swarm;
      this.#hooks.sink.event({ type: "swarm", swarm });
    }
  }

  #spawnMember(key: string, member: LocalSwarmMember): void {
    const { registry } = this.#hooks;
    const agent = registry.spawn(key, { kind: "swarm", subagent: swarmSubagentStart(member) });
    if (member.state !== "working") {
      if (member.conversationId !== null) {
        registry.trackConversation(member.conversationId, agent);
        agent.attach(member.conversationId, null);
      }
      registry.finish(agent, "completed", null);
      return;
    }
    if (member.conversationId !== null) {
      this.#hooks.attach(agent, member.conversationId);
    }
  }

  #updateMember(agent: TrackedAgent, member: LocalSwarmMember): void {
    const { registry } = this.#hooks;
    if (member.state !== "working") {
      if (agent.running) {
        registry.finish(agent, "completed", agent.tailer?.summary ?? null);
      }
      return;
    }
    if (!agent.running) {
      registry.revive(agent, swarmSubagentStart(member));
      if (member.conversationId !== null) {
        this.#hooks.attach(agent, member.conversationId);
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
      this.#hooks.sink.event({
        type: "subagent.changed",
        key: agent.key,
        change: {
          ...(nextModel === null ? {} : { model: nextModel }),
          ...(progressChanged ? { progress } : {}),
        },
      });
    }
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
