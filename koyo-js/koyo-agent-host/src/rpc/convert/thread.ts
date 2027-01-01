import { create } from "@bufbuild/protobuf";

import * as pb from "../../gen/koyo/chat/v1/records_pb";
import type { Arrival, Place } from "../../protocol/arrival";
import { ItemId, MessageId, RunId, ThreadId } from "../../protocol/ids";
import type { Rows } from "../../protocol/methods";
import type {
  Attachment,
  Beside,
  FileChange,
  Plan,
  PlanStep,
  Prompt,
  Run,
  Thread,
} from "../../protocol/model";
import {
  BRIEF,
  EFFORT,
  FAILURE_KIND,
  MODE,
  RUN_STATUS,
  STEP_STATUS,
  STOPPED_BY,
  TITLE_SOURCE,
} from "./enums";
import { readItem, wireItem } from "./items";
import { readRequest, wireRequest } from "./requests";
import {
  readArtifact,
  readOrchestrator,
  readSwarm,
  wireArtifact,
  wireOrchestrator,
  wireSwarm,
} from "./swarm";
import { given, id, orNone, orNull } from "./values";

/** A chat as the wire has it. */
export function wireThread(thread: Thread): pb.Thread {
  return create(pb.ThreadSchema, {
    id: thread.id,
    cwd: thread.cwd,
    title: thread.title,
    titleSource: TITLE_SOURCE.wire(thread.titleSource),
    provider: thread.provider,
    model: orNone(thread.model),
    effort: EFFORT.wireOrNone(thread.effort),
    fast: thread.fast,
    permission: MODE.wireOrNone(thread.permission),
    plan: thread.plan,
    sessionId: orNone(thread.sessionId),
    resumeAt: orNone(thread.resumeAt),
    filesSettledAt: orNone(thread.filesSettledAt),
    queueHeld: thread.queueHeld,
    tabOpen: thread.tabOpen,
    parent: thread.parent === null ? undefined : create(pb.ThreadParentSchema, thread.parent),
    progress: thread.progress === null ? undefined : wirePlan(thread.progress),
    folders: thread.folders,
    arrival: thread.arrival === null ? undefined : wireArrival(thread.arrival),
    brief: BRIEF.wireOrNone(thread.brief),
    swarm: thread.swarm === null ? undefined : wireSwarm(thread.swarm),
    artifacts: thread.artifacts.map(wireArtifact),
    additionalDirectories: thread.additionalDirectories,
    agent: orNone(thread.agent),
    orchestrator: thread.orchestrator === null ? undefined : wireOrchestrator(thread.orchestrator),
    createdAt: thread.createdAt,
    updatedAt: thread.updatedAt,
    readAt: orNone(thread.readAt),
    seq: BigInt(thread.seq),
  });
}

/** A chat the wire carries, as another host handed it over. */
export function readThread(wire: pb.Thread): Thread {
  const parent = wire.parent === undefined
    ? null
    : {
        threadId: id(ThreadId, wire.parent.threadId, "A parent's chat"),
        itemId: id(ItemId, wire.parent.itemId, "A parent's row"),
      };
  return {
    id: id(ThreadId, wire.id, "A chat"),
    cwd: wire.cwd,
    title: wire.title,
    titleSource: TITLE_SOURCE.read(wire.titleSource, "A title's source"),
    provider: wire.provider,
    model: orNull(wire.model),
    effort: EFFORT.readOrNone(wire.effort, "An effort"),
    fast: wire.fast,
    permission: MODE.readOrNone(wire.permission, "A mode"),
    plan: wire.plan,
    sessionId: orNull(wire.sessionId),
    resumeAt: orNull(wire.resumeAt),
    filesSettledAt: orNull(wire.filesSettledAt),
    queueHeld: wire.queueHeld,
    tabOpen: wire.tabOpen,
    parent,
    progress: wire.progress === undefined ? null : readPlan(wire.progress),
    folders: wire.folders,
    arrival: wire.arrival === undefined ? null : readArrival(wire.arrival),
    brief: BRIEF.readOrNone(wire.brief, "A brief"),
    swarm: wire.swarm === undefined ? null : readSwarm(wire.swarm),
    artifacts: wire.artifacts.map(readArtifact),
    additionalDirectories: wire.additionalDirectories,
    agent: orNull(wire.agent),
    orchestrator: wire.orchestrator === undefined ? null : readOrchestrator(wire.orchestrator),
    createdAt: wire.createdAt,
    updatedAt: wire.updatedAt,
    readAt: orNull(wire.readAt),
    seq: Number(wire.seq),
  };
}

function wireStep(step: PlanStep): pb.PlanStep {
  return create(pb.PlanStepSchema, {
    id: step.id,
    title: step.title,
    detail: orNone(step.detail),
    status: STEP_STATUS.wire(step.status),
    startedAt: orNone(step.startedAt),
    endedAt: orNone(step.endedAt),
  });
}

function readStep(wire: pb.PlanStep): PlanStep {
  return {
    id: wire.id,
    title: wire.title,
    detail: orNull(wire.detail),
    status: STEP_STATUS.read(wire.status, "A step's status"),
    startedAt: orNull(wire.startedAt),
    endedAt: orNull(wire.endedAt),
  };
}

function wirePlan(plan: Plan): pb.Plan {
  return create(pb.PlanSchema, {
    phases: plan.phases.map(({ steps, ...step }) => create(pb.PlanPhaseSchema, {
      step: wireStep(step),
      steps: steps.map(wireStep),
    })),
    now: orNone(plan.now),
    startedAt: orNone(plan.startedAt),
    updatedAt: plan.updatedAt,
  });
}

function readPlan(wire: pb.Plan): Plan {
  return {
    phases: wire.phases.map((phase) => ({
      ...readStep(given(phase.step, "A phase")),
      steps: phase.steps.map(readStep),
    })),
    now: orNull(wire.now),
    startedAt: orNull(wire.startedAt),
    updatedAt: wire.updatedAt,
  };
}

function readPlace(wire: pb.Place | undefined, what: string): Place {
  const { host, system, folder } = given(wire, what);
  return { host, system, folder };
}

export function wireArrival(arrival: Arrival): pb.Arrival {
  return create(pb.ArrivalSchema, {
    from: create(pb.PlaceSchema, arrival.from),
    to: create(pb.PlaceSchema, arrival.to),
    files: arrival.files,
  });
}

export function readArrival(wire: pb.Arrival): Arrival {
  return {
    from: readPlace(wire.from, "Where the worktree was"),
    to: readPlace(wire.to, "Where the worktree is"),
    files: wire.files,
  };
}

export function wireAttachment(attachment: Attachment): pb.Attachment {
  return create(pb.AttachmentSchema, { ...attachment, sources: attachment.sources ?? [] });
}

export function readAttachment(wire: pb.Attachment): Attachment {
  const { file, name, mime, sources, keptAt, title } = wire;
  return {
    file,
    name,
    mime,
    ...(sources.length === 0 ? {} : { sources }),
    ...(keptAt === undefined ? {} : { keptAt }),
    ...(title === undefined ? {} : { title }),
  };
}

export function wirePrompt(prompt: Prompt): pb.Prompt {
  return create(pb.PromptSchema, {
    messageId: prompt.messageId,
    text: prompt.text,
    attachments: prompt.attachments.map(wireAttachment),
  });
}

export function readPrompt(wire: pb.Prompt | undefined): Prompt {
  const prompt = given(wire, "A message");
  return {
    messageId: id(MessageId, prompt.messageId, "A message"),
    text: prompt.text,
    attachments: prompt.attachments.map(readAttachment),
  };
}

export function wireBeside(beside: Beside): pb.Beside {
  return create(pb.BesideSchema, {
    subagents: BigInt(beside.subagents),
    tasks: BigInt(beside.tasks),
  });
}

function wireFile(file: FileChange): pb.FileChange {
  return create(pb.FileChangeSchema, {
    path: file.path,
    added: BigInt(file.added),
    removed: BigInt(file.removed),
  });
}

export function wireRun(run: Run): pb.Run {
  const { failure, usage, stop } = run;
  return create(pb.RunSchema, {
    id: run.id,
    threadId: run.threadId,
    status: RUN_STATUS.wire(run.status),
    prompt: wirePrompt(run.prompt),
    model: orNone(run.model),
    effort: EFFORT.wireOrNone(run.effort),
    permission: MODE.wireOrNone(run.permission),
    plan: run.plan,
    requestedAt: run.requestedAt,
    startedAt: orNone(run.startedAt),
    endedAt: orNone(run.endedAt),
    stop: stop === null
      ? undefined
      : { requestedAt: stop.requestedAt, by: STOPPED_BY.wire(stop.by), force: stop.force },
    failure: failure === null
      ? undefined
      : {
          kind: FAILURE_KIND.wire(failure.kind),
          message: failure.message,
          retryAt: orNone(failure.retryAt),
          actionUrl: orNone(failure.actionUrl),
        },
    usage: usage === null
      ? undefined
      : {
          inputTokens: BigInt(usage.inputTokens),
          outputTokens: BigInt(usage.outputTokens),
          cacheReadTokens: BigInt(usage.cacheReadTokens),
          cacheCreationTokens: BigInt(usage.cacheCreationTokens),
          costUsd: orNone(usage.costUsd),
          contextTokens: usage.contextTokens === null ? undefined : BigInt(usage.contextTokens),
          contextWindow: usage.contextWindow === null ? undefined : BigInt(usage.contextWindow),
        },
    files: run.files.map(wireFile),
    seq: BigInt(run.seq),
  });
}

/** A count the wire carries, as the host keeps it; none is `null`. */
function countOrNull(count: bigint | undefined): number | null {
  return count === undefined ? null : Number(count);
}

export function readRun(wire: pb.Run): Run {
  const { failure, usage, stop } = wire;
  return {
    id: id(RunId, wire.id, "A turn"),
    threadId: id(ThreadId, wire.threadId, "A turn's chat"),
    status: RUN_STATUS.read(wire.status, "A turn's status"),
    prompt: readPrompt(wire.prompt),
    model: orNull(wire.model),
    effort: EFFORT.readOrNone(wire.effort, "An effort"),
    permission: MODE.readOrNone(wire.permission, "A mode"),
    plan: wire.plan,
    requestedAt: wire.requestedAt,
    startedAt: orNull(wire.startedAt),
    endedAt: orNull(wire.endedAt),
    stop: stop === undefined
      ? null
      : {
          requestedAt: stop.requestedAt,
          by: STOPPED_BY.read(stop.by, "Who stopped a turn"),
          force: stop.force,
        },
    failure: failure === undefined
      ? null
      : {
          kind: FAILURE_KIND.read(failure.kind, "A failure"),
          message: failure.message,
          retryAt: orNull(failure.retryAt),
          actionUrl: orNull(failure.actionUrl),
        },
    usage: usage === undefined
      ? null
      : {
          inputTokens: Number(usage.inputTokens),
          outputTokens: Number(usage.outputTokens),
          cacheReadTokens: Number(usage.cacheReadTokens),
          cacheCreationTokens: Number(usage.cacheCreationTokens),
          costUsd: orNull(usage.costUsd),
          contextTokens: countOrNull(usage.contextTokens),
          contextWindow: countOrNull(usage.contextWindow),
        },
    files: wire.files.map(({ path, added, removed }) => ({
      path,
      added: Number(added),
      removed: Number(removed),
    })),
    seq: Number(wire.seq),
  };
}

export function wireRows(rows: Rows): pb.Rows {
  return create(pb.RowsSchema, {
    runs: rows.runs.map(wireRun),
    items: rows.items.map(wireItem),
    requests: rows.requests.map(wireRequest),
  });
}

export function readRows(wire: pb.Rows | undefined): Rows {
  const rows = given(wire, "The rows");
  return {
    runs: rows.runs.map(readRun),
    items: rows.items.map(readItem),
    requests: rows.requests.map(readRequest),
  };
}
