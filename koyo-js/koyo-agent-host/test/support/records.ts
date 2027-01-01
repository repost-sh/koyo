import { ItemId, MessageId, newId, RequestId, RunId, ThreadId } from "../../src/protocol/ids";
import type { CreateParams } from "../../src/protocol/methods";
import type {
  Item,
  Request,
  RequestPayload,
  Run,
  RunStatus,
  Thread,
} from "../../src/protocol/model";
import type { TimelinePlace } from "../../src/threads/records";

const AT = "2026-11-03T18:00:00.000Z";

export function thread(): Thread {
  return {
    id: newId(ThreadId),
    cwd: "/Users/ana/code/ledger",
    title: "",
    titleSource: "seed",
    provider: "fake",
    model: null,
    effort: null,
    fast: false,
    permission: null,
    plan: false,
    contextWindow: null,
    sessionId: null,
    resumeAt: null,
    filesSettledAt: null,
    queueHeld: false,
    tabOpen: true,
    parent: null,
    folders: [],
    arrival: null,
    brief: null,
    progress: null,
    swarm: null,
    artifacts: [],
    additionalDirectories: [],
    agent: null,
    orchestrator: null,
    createdAt: AT,
    updatedAt: AT,
    readAt: null,
    seq: 0,
  };
}

export function run(of: Thread, status: RunStatus = "completed"): Run {
  return {
    id: newId(RunId),
    threadId: of.id,
    status,
    prompt: { messageId: newId(MessageId), text: "Find the flaky test.", attachments: [] },
    model: null,
    effort: null,
    permission: null,
    plan: false,
    requestedAt: AT,
    startedAt: null,
    endedAt: null,
    stop: null,
    failure: null,
    usage: null,
    files: [],
    seq: 0,
  };
}

/** The place of an item at `ordinal`. */
export function placed(ordinal: number): TimelinePlace {
  return { ordinal, at: AT };
}

export type TextItem = Extract<Item, { kind: "assistant_text" }>;

export function text(of: Run, ordinal: number, words = ""): TextItem {
  return {
    id: newId(ItemId),
    threadId: of.threadId,
    runId: of.id,
    ordinal,
    status: "completed",
    seq: 0,
    at: AT,
    kind: "assistant_text",
    payload: { text: words },
  };
}

/** What `threads.create` is asked for a chat in the ledger repository. */
export const CREATE: CreateParams = {
  cwd: "/Users/ana/code/ledger",
  provider: "fake",
  model: null,
  effort: null,
  fast: false,
  permission: null,
  plan: false,
  brief: null,
};

const PLAN: RequestPayload = { kind: "plan", markdown: "# Plan" };

/** An approval of `bun test` a turn asks for. */
export const APPROVAL: RequestPayload = {
  kind: "approval",
  tool: "Bash",
  family: "command",
  title: "Run a command",
  label: "bun test",
  detail: "bun test",
  change: null,
  input: { command: "bun test" },
  reason: null,
  allowSession: null,
};

/** A pending request of `of`'s, a plan unless it says otherwise. */
export function request(of: Run, payload = PLAN): Request {
  return {
    id: newId(RequestId),
    threadId: of.threadId,
    runId: of.id,
    status: "pending",
    payload,
    answer: null,
    createdAt: AT,
    resolvedAt: null,
    seq: 0,
  };
}
