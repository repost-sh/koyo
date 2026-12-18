import * as chat from "../../gen/koyo/chat/v1/chat_pb";
import * as pb from "../../gen/koyo/chat/v1/records_pb";
import type { CliChatState, CliSetup } from "../../protocol/cli";
import { HostError } from "../../protocol/errors";
import type { LimitStatus } from "../../protocol/limits";
import type {
  ClientKind,
  Delivered,
  Delivery,
  ProviderState,
} from "../../protocol/methods";
import type {
  Effort,
  FailureKind,
  ItemStatus,
  Mode,
  NoticeLevel,
  RequestKind,
  RunStatus,
  Status,
  StepStatus,
  ToolFamily,
} from "../../protocol/model";

/**
 * A value of the host's own, as the words it's kept in, and the number of the wire's enum that
 * says it, both ways. Zero is said of no value: what the host leaves out, `null`.
 */
export interface Pairs<D extends string, W extends number> {
  /** `value` as the wire says it. */
  readonly wire: (value: D) => W;
  /** `value` as the wire says it, `null` as zero. */
  readonly wireOrNone: (value: D | null) => W | 0;
  /** What the wire's `number` says, which must be one of the values; else a bad request. */
  readonly read: (number: number, what: string) => D;
  /** What the wire's `number` says, `null` for zero. */
  readonly readOrNone: (number: number, what: string) => D | null;
  /** What the wire's `number` says, if it's one of the values. */
  readonly find: (number: number) => D | undefined;
}

/** The pairs of the values `byValue` names, each with its number. */
export function pairs<D extends string, W extends number>(
  byValue: Readonly<Record<D, W>>,
): Pairs<D, W> {
  const isValue = (key: string): key is D => Object.hasOwn(byValue, key);
  const byNumber = new Map<number, D>(
    Object.keys(byValue).filter(isValue).map((value) => [byValue[value], value]),
  );
  const read = (number: number, what: string): D => {
    const value = byNumber.get(number);
    if (value === undefined) {
      throw new HostError("bad_request", `${what} ${String(number)} isn't one this host knows.`);
    }
    return value;
  };
  return {
    wire: (value) => byValue[value],
    wireOrNone: (value) => value === null ? 0 : byValue[value],
    read,
    readOrNone: (number, what) => number === 0 ? null : read(number, what),
    find: (number) => byNumber.get(number),
  };
}

export const MODE = pairs<Mode, pb.Mode>({
  ask: pb.Mode.ASK,
  accept_edits: pb.Mode.ACCEPT_EDITS,
  auto: pb.Mode.AUTO,
  full_access: pb.Mode.FULL_ACCESS,
});

export const EFFORT = pairs<Effort, pb.Effort>({
  low: pb.Effort.LOW,
  medium: pb.Effort.MEDIUM,
  high: pb.Effort.HIGH,
  xhigh: pb.Effort.XHIGH,
  max: pb.Effort.MAX,
});

export const BRIEF = pairs<"environment", pb.Brief>({ environment: pb.Brief.ENVIRONMENT });

export const TITLE_SOURCE = pairs<"seed" | "generated" | "user", pb.TitleSource>({
  seed: pb.TitleSource.SEED,
  generated: pb.TitleSource.GENERATED,
  user: pb.TitleSource.USER,
});

export const STEP_STATUS = pairs<StepStatus, pb.StepStatus>({
  pending: pb.StepStatus.PENDING,
  running: pb.StepStatus.RUNNING,
  done: pb.StepStatus.DONE,
  blocked: pb.StepStatus.BLOCKED,
  skipped: pb.StepStatus.SKIPPED,
});

export const RUN_STATUS = pairs<RunStatus, pb.RunStatus>({
  queued: pb.RunStatus.QUEUED,
  starting: pb.RunStatus.STARTING,
  running: pb.RunStatus.RUNNING,
  stopping: pb.RunStatus.STOPPING,
  completed: pb.RunStatus.COMPLETED,
  interrupted: pb.RunStatus.INTERRUPTED,
  failed: pb.RunStatus.FAILED,
  removed: pb.RunStatus.REMOVED,
});

export const FAILURE_KIND = pairs<FailureKind, pb.FailureKind>({
  api: pb.FailureKind.API,
  usage_limit: pb.FailureKind.USAGE_LIMIT,
  auth: pb.FailureKind.AUTH,
  suspended: pb.FailureKind.SUSPENDED,
  overloaded: pb.FailureKind.OVERLOADED,
  process: pb.FailureKind.PROCESS,
  host: pb.FailureKind.HOST,
});

export const STOPPED_BY = pairs<"person" | "host", pb.StoppedBy>({
  person: pb.StoppedBy.PERSON,
  host: pb.StoppedBy.HOST,
});

export const ITEM_STATUS = pairs<ItemStatus, pb.ItemStatus>({
  pending: pb.ItemStatus.PENDING,
  running: pb.ItemStatus.RUNNING,
  completed: pb.ItemStatus.COMPLETED,
  failed: pb.ItemStatus.FAILED,
  declined: pb.ItemStatus.DECLINED,
  interrupted: pb.ItemStatus.INTERRUPTED,
});

export const DELIVERED = pairs<"turn" | "steer", pb.Delivered>({
  turn: pb.Delivered.TURN,
  steer: pb.Delivered.STEER,
});

export const TOOL_FAMILY = pairs<ToolFamily, pb.ToolFamily>({
  command: pb.ToolFamily.COMMAND,
  read: pb.ToolFamily.READ,
  edit: pb.ToolFamily.EDIT,
  search: pb.ToolFamily.SEARCH,
  web: pb.ToolFamily.WEB,
  mcp: pb.ToolFamily.MCP,
  agent: pb.ToolFamily.AGENT,
  todo: pb.ToolFamily.TODO,
  skill: pb.ToolFamily.SKILL,
  other: pb.ToolFamily.OTHER,
});

export const TODO_STATUS = pairs<"pending" | "in_progress" | "completed", pb.TodoStatus>({
  pending: pb.TodoStatus.PENDING,
  in_progress: pb.TodoStatus.IN_PROGRESS,
  completed: pb.TodoStatus.COMPLETED,
});

export const COMPACTION_TRIGGER = pairs<"manual" | "auto", pb.CompactionTrigger>({
  manual: pb.CompactionTrigger.MANUAL,
  auto: pb.CompactionTrigger.AUTO,
});

export const NOTICE_LEVEL = pairs<NoticeLevel, pb.NoticeLevel>({
  info: pb.NoticeLevel.INFO,
  warning: pb.NoticeLevel.WARNING,
  error: pb.NoticeLevel.ERROR,
});

export const REQUEST_KIND = pairs<RequestKind, pb.RequestKind>({
  approval: pb.RequestKind.APPROVAL,
  question: pb.RequestKind.QUESTION,
  plan: pb.RequestKind.PLAN,
});

export const REQUEST_STATUS = pairs<
  "pending" | "answered" | "cancelled" | "expired",
  pb.RequestStatus
>({
  pending: pb.RequestStatus.PENDING,
  answered: pb.RequestStatus.ANSWERED,
  cancelled: pb.RequestStatus.CANCELLED,
  expired: pb.RequestStatus.EXPIRED,
});

export const DECISION = pairs<"allow" | "allow_session" | "deny" | "cancel", pb.Decision>({
  allow: pb.Decision.ALLOW,
  allow_session: pb.Decision.ALLOW_SESSION,
  deny: pb.Decision.DENY,
  cancel: pb.Decision.CANCEL,
});

export const PLAN_DECISION = pairs<"implement" | "dismiss", pb.PlanDecision>({
  implement: pb.PlanDecision.IMPLEMENT,
  dismiss: pb.PlanDecision.DISMISS,
});

export const THREAD_STATUS = pairs<Status, pb.ThreadStatus>({
  idle: pb.ThreadStatus.IDLE,
  working: pb.ThreadStatus.WORKING,
  failed: pb.ThreadStatus.FAILED,
});

export const LIMIT_STATUS = pairs<LimitStatus, pb.LimitStatus>({
  allowed: pb.LimitStatus.ALLOWED,
  allowed_warning: pb.LimitStatus.ALLOWED_WARNING,
  rejected: pb.LimitStatus.REJECTED,
});

export const LIMIT_WINDOW = pairs<
  "five_hour"
  | "seven_day"
  | "seven_day_opus"
  | "seven_day_sonnet"
  | "seven_day_overage_included"
  | "overage",
  pb.LimitWindowName
>({
  five_hour: pb.LimitWindowName.FIVE_HOUR,
  seven_day: pb.LimitWindowName.SEVEN_DAY,
  seven_day_opus: pb.LimitWindowName.SEVEN_DAY_OPUS,
  seven_day_sonnet: pb.LimitWindowName.SEVEN_DAY_SONNET,
  seven_day_overage_included: pb.LimitWindowName.SEVEN_DAY_OVERAGE_INCLUDED,
  overage: pb.LimitWindowName.OVERAGE,
});

export const PROVIDER_STATE = pairs<ProviderState, pb.ProviderState>({
  ready: pb.ProviderState.READY,
  missing: pb.ProviderState.MISSING,
  signed_out: pb.ProviderState.SIGNED_OUT,
  error: pb.ProviderState.ERROR,
});

export const CLI_SETUP = pairs<CliSetup, pb.CliSetup>({
  needed: pb.CliSetup.NEEDED,
  done: pb.CliSetup.DONE,
});

export const CLI_CHAT_STATE = pairs<CliChatState, pb.CliChatState>({
  idle: pb.CliChatState.IDLE,
  working: pb.CliChatState.WORKING,
  needs_you: pb.CliChatState.NEEDS_YOU,
  ended: pb.CliChatState.ENDED,
});

export const DELIVERY = pairs<Delivery, chat.Delivery>({
  auto: chat.Delivery.AUTO,
  queue: chat.Delivery.QUEUE,
});

export const DELIVERED_AS = pairs<Delivered, chat.DeliveredAs>({
  started: chat.DeliveredAs.STARTED,
  queued: chat.DeliveredAs.QUEUED,
  steered: chat.DeliveredAs.STEERED,
});

const CLIENT_KIND = pairs<Exclude<ClientKind, "other">, chat.ClientKind>({
  app: chat.ClientKind.APP,
  mobile: chat.ClientKind.MOBILE,
  koyo: chat.ClientKind.KOYO,
  cli: chat.ClientKind.CLI,
  test: chat.ClientKind.TEST,
});

/** What a client said it is as it opened its session: one this host doesn't know is no app. */
export function clientKind(number: number): ClientKind {
  return CLIENT_KIND.find(number) ?? "other";
}
