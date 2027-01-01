import { create } from "@bufbuild/protobuf";

import * as pb from "../../gen/koyo/chat/v1/records_pb";
import { ThreadId } from "../../protocol/ids";
import type {
  Artifact,
  Orchestrator,
  OrchestratorPhase,
  Swarm,
  SwarmMemberState,
} from "../../protocol/swarm";
import { pairs } from "./enums";
import { id, orNone, orNull } from "./values";

const SWARM_STATE = pairs<SwarmMemberState, pb.SwarmMemberState>({
  working: pb.SwarmMemberState.WORKING,
  waiting: pb.SwarmMemberState.WAITING,
  stopped: pb.SwarmMemberState.STOPPED,
  killed: pb.SwarmMemberState.KILLED,
});

const ORCHESTRATOR_PHASE = pairs<OrchestratorPhase, pb.OrchestratorPhase>({
  planning: pb.OrchestratorPhase.PLANNING,
  executing: pb.OrchestratorPhase.EXECUTING,
});

/** Converts a host `Swarm` into its protobuf representation. */
export function wireSwarm(swarm: Swarm): pb.Swarm {
  return create(pb.SwarmSchema, {
    id: swarm.id,
    title: swarm.title,
    goal: swarm.goal === null ? undefined : create(pb.SwarmGoalSchema, swarm.goal),
    threads: swarm.threads.map((thread) => create(pb.SwarmThreadSchema, thread)),
    members: swarm.members.map((member) => create(pb.SwarmMemberSchema, {
      name: member.name,
      role: member.role,
      state: SWARM_STATE.wire(member.state),
      model: orNone(member.model),
      workspace: orNone(member.workspace),
      task: orNone(member.task),
      threadId: orNone(member.threadId),
      lastSeq: BigInt(member.lastSeq),
    })),
    posts: swarm.posts.map((post) => create(pb.SwarmPostSchema, {
      seq: BigInt(post.seq),
      author: post.author,
      text: post.text,
      kind: orNone(post.kind),
      channel: orNone(post.channel),
      at: orNone(post.at),
    })),
    screenshots: swarm.screenshots.map((shot) => create(pb.SwarmScreenshotSchema, {
      path: shot.path,
      caption: shot.caption,
      author: shot.author,
      seq: BigInt(shot.seq),
    })),
  });
}

/** Reads a protobuf `Swarm` back into the host model. */
export function readSwarm(wire: pb.Swarm): Swarm {
  return {
    id: wire.id,
    title: wire.title,
    goal: wire.goal === undefined ? null : { title: wire.goal.title, line: wire.goal.line },
    threads: wire.threads.map((thread) => ({
      id: thread.id,
      title: thread.title,
      goal: thread.goal,
      members: thread.members,
    })),
    members: wire.members.map((member) => ({
      name: member.name,
      role: member.role,
      state: SWARM_STATE.read(member.state, "A swarm member's state"),
      model: orNull(member.model),
      workspace: orNull(member.workspace),
      task: orNull(member.task),
      threadId: member.threadId === undefined
        ? null
        : id(ThreadId, member.threadId, "A swarm member's chat"),
      lastSeq: Number(member.lastSeq),
    })),
    posts: wire.posts.map((post) => ({
      seq: Number(post.seq),
      author: post.author,
      text: post.text,
      kind: orNull(post.kind),
      channel: orNull(post.channel),
      at: orNull(post.at),
    })),
    screenshots: wire.screenshots.map((shot) => ({
      path: shot.path,
      caption: shot.caption,
      author: shot.author,
      seq: Number(shot.seq),
    })),
  };
}

/** Converts a host `Artifact` into its protobuf representation. */
export function wireArtifact(artifact: Artifact): pb.Artifact {
  return create(pb.ArtifactSchema, {
    path: artifact.path,
    title: artifact.title,
    summary: orNone(artifact.summary),
    userFacing: artifact.userFacing,
    requestFeedback: artifact.requestFeedback,
    content: orNone(artifact.content),
  });
}

/** Reads a protobuf `Artifact` back into the host model. */
export function readArtifact(wire: pb.Artifact): Artifact {
  return {
    path: wire.path,
    title: wire.title,
    summary: orNull(wire.summary),
    userFacing: wire.userFacing,
    requestFeedback: wire.requestFeedback,
    content: orNull(wire.content),
  };
}

/** Converts a host `Orchestrator` into its protobuf representation. */
export function wireOrchestrator(orchestrator: Orchestrator): pb.Orchestrator {
  return create(pb.OrchestratorSchema, {
    phase: ORCHESTRATOR_PHASE.wire(orchestrator.phase),
    plannerModel: orNone(orchestrator.plannerModel),
    executorModel: orNone(orchestrator.executorModel),
    activeModel: orNone(orchestrator.activeModel),
    handoffs: BigInt(orchestrator.handoffs),
    planPath: orNone(orchestrator.planPath),
  });
}

/** Reads a protobuf `Orchestrator` back into the host model. */
export function readOrchestrator(wire: pb.Orchestrator): Orchestrator {
  return {
    phase: ORCHESTRATOR_PHASE.read(wire.phase, "An orchestrator phase"),
    plannerModel: orNull(wire.plannerModel),
    executorModel: orNull(wire.executorModel),
    activeModel: orNull(wire.activeModel),
    handoffs: Number(wire.handoffs),
    planPath: orNull(wire.planPath),
  };
}
