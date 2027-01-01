import type { UUID } from "node:crypto";

import type { Machine } from "../daemon/machine";
import type { KoyoServer, Place } from "../place/place";
import type { ChecklistEntry } from "../progress/entries";
import type { Brief } from "../protocol/brief";
import type { CliConfig } from "../protocol/cli";
import { HostError } from "../protocol/errors";
import type { AccountLimits } from "../protocol/limits";
import type {
  Catalog,
  FilesBack,
  Preferences,
  ProviderCapabilities,
  ProviderStatus,
} from "../protocol/methods";
import type {
  Effort, Failure, FailureKind, Item, Mode, NoticeLevel, Plan, ProviderId, RequestPayload,
  Response, SubagentUsage, Usage,
} from "../protocol/model";
import type { Artifact, Orchestrator, Swarm } from "../protocol/swarm";
import type { ProviderCli } from "./cli";
import type { Picture } from "./shared/prompts";

export type Capabilities = Readonly<ProviderCapabilities>;

export const ALL_CAPABILITIES: Capabilities = {
  steer: true,
  resume: true,
  images: true,
  compact: true,
  plan: true,
  rewind: true,
  restoreFiles: true,
  subagents: true,
  fork: false,
  multimodal: false,
};

export const NO_CAPABILITIES: Capabilities = {
  steer: false,
  resume: false,
  images: false,
  compact: false,
  plan: false,
  rewind: false,
  restoreFiles: false,
  subagents: false,
  fork: false,
  multimodal: false,
};

/**
 * What a provider reports for `ListProviders`; the host adds how its chats run in Koyo's
 * chat view and in its own CLI.
 */
export type ProviderReport = Omit<ProviderStatus, "chatView" | "cli">;

type ReportBase = Pick<ProviderReport, "provider" | "name" | "state">;
type ReportOptional = Partial<Omit<ProviderReport, keyof ReportBase>>;

/** Builds a `ProviderReport` with every omitted nullable field defaulted to `null`. */
export function providerReport(report: ReportBase & ReportOptional): ProviderReport {
  return {
    provider: report.provider,
    name: report.name,
    state: report.state,
    executable: report.executable ?? null,
    version: report.version ?? null,
    account: report.account ?? null,
    message: report.message ?? null,
    authMethod: report.authMethod ?? null,
    installCommand: report.installCommand ?? null,
    signInCommand: report.signInCommand ?? null,
  };
}

/** What putting a conversation's files back would change, by the provider's names for them. */
export type FileChanges = Omit<FilesBack, "blocked">;

/** What a session is opened with. */
export interface SessionSpec {
  /** The chat's id, which Koyo's MCP server names it by. */
  readonly threadId: string;
  readonly cwd: string;
  /** The conversation's id, minted before the first turn when the host mints it, else null until
   * the session reports it. */
  readonly sessionId: string | null;
  /** Whether the conversation has turns already, to continue rather than start. */
  readonly resume: boolean;
  readonly model: string | null;
  readonly effort: Effort | null;
  readonly fast: boolean;
  /**
   * The chat's mode, else Koyo's default; `null` when neither names one, so the provider's
   * own settings choose.
   */
  readonly permission: Mode | null;
  readonly plan: boolean;
  /** The entry of the conversation to go on from, dropping what came after; else its latest. */
  readonly resumeAt: string | null;
  /**
   * How the session starts Koyo's MCP server in the chat's place, while the person has Koyo's
   * tools on (`Place.koyoServer`).
   */
  readonly koyoTools: KoyoServer | null;
  /** Whether the agent keeps the chat's plan with Koyo's progress tool, as Koyo's settings say. */
  readonly progress: boolean;
  /** Whether Koyo adds its own instructions to the agent's, as Koyo's settings say. */
  readonly instructions: boolean;
  /** What the chat was created to do, which the session is told whatever Koyo's settings say. */
  readonly brief: Brief | null;
  /** Additional workspace directories granted to the session (`--add-dir`). */
  readonly additionalDirectories?: readonly string[];
  /** Custom agent profile name (`--agent`). */
  readonly agent?: string | null;
  /** Context window size in tokens; `null` leaves it to the model's default. */
  readonly contextWindow?: number | null;
}

/** A change to a live session's settings. */
export type SessionChange = Partial<
  Pick<SessionSpec, "model" | "effort" | "fast" | "permission" | "plan" | "contextWindow">
>;

/** A prompt as a session takes it: its id is fresh for every send (T3 adapter pitfall 7). */
export interface TurnInput {
  readonly promptId: UUID;
  readonly text: string;
  /** Files by their path on disk. */
  readonly attachments: readonly { readonly path: string; readonly mime: string }[];
  /**
   * Whether the turn compacts the conversation (Koyo's `/compact`), which a provider does in
   * its own way; a message joining a running turn never does.
   */
  readonly compact: boolean;
}

/**
 * What the providers follow: the person's preferences (`SetPreferences`) on what the machine
 * runs (`machine.json`), with the host's own `koyo` for Koyo's tools while they're on.
 */
export type Config = Readonly<
  Omit<Machine, "cli">
  & Omit<Preferences, "koyoTools" | "cli">
  & {
    /** The `koyo` a chat's session starts as its MCP server; `null` while Koyo's tools are off. */
    koyoTools: string | null;
    /** How each provider's own CLI starts, by provider; one not named starts as it comes. */
    cli: Readonly<Record<ProviderId, CliConfig>>;
  }
>;

/** What `preferences` come to on `machine`, for a host whose own `koyo` is `koyo`. */
export function configOf(preferences: Preferences, machine: Machine, koyo: string): Config {
  const providers = new Set([...Object.keys(preferences.cli), ...Object.keys(machine.cli)]);
  const cli = Object.fromEntries([...providers].map((id) => {
    const chosen = preferences.cli[id];
    const run = machine.cli[id];
    const config: CliConfig = {
      model: chosen?.model ?? null,
      effort: chosen?.effort ?? null,
      mode: chosen?.mode ?? null,
      arguments: run?.arguments ?? [],
      environment: run?.environment ?? {},
    };
    return [id, config];
  }));
  return {
    ...machine,
    ...preferences,
    koyoTools: preferences.koyoTools ? koyo : null,
    cli,
  };
}

/** Nothing chosen and nothing said of the machine: what a provider has until it's told. */
export const DEFAULT_CONFIG: Config = {
  antigravityProfile: null,
  antigravitySandbox: false,
  defaultMode: null,
  koyoTools: null,
  progress: false,
  instructions: true,
  cli: {},
};

/** How a turn ended. */
export type Outcome = "completed" | "interrupted" | "failed";

/** Builds a `Failure` with optional retry time and action link defaulted to `null`. */
export function failureOf(
  kind: FailureKind,
  message: string,
  detail: { readonly retryAt?: string | null; readonly actionUrl?: string | null } = {},
): Failure {
  return {
    kind,
    message,
    retryAt: detail.retryAt ?? null,
    actionUrl: detail.actionUrl ?? null,
  };
}

/** A failure of the agent's process, as a person reads it. */
export function processFailure(message: string): Failure {
  return failureOf("process", message);
}

/** Each kind of item as its kind and payload alone. */
type Body<I> = I extends { kind: unknown; payload: unknown } ? Pick<I, "kind" | "payload"> : never;

/** An item as a provider describes it: what it is, without where the thread keeps it. */
export type ItemBody = Body<Item>;

/**
 * What's said of a turn's timeline. `key` is the provider's own stable name for an item (a tool
 * use's id, a message's id and block); the actor gives the item its id and place the first
 * time it sees the key.
 */
export type ItemEvent =
  | { readonly type: "item.started"; readonly key: string; readonly item: ItemBody }
  | { readonly type: "item.appended"; readonly key: string; readonly text: string }
  | {
    readonly type: "item.updated";
    readonly key: string;
    readonly item: ItemBody;
    readonly status: Item["status"];
    /** The pictures a tool gave back that no report before had, which the thread keeps. */
    readonly pictures?: readonly Picture[];
  }
  | { readonly type: "notice"; readonly level: NoticeLevel; readonly text: string };

/** A subagent as it starts, or starts again. */
export interface SubagentStart {
  readonly description: string;
  readonly agentType: string | null;
  /** What it was asked, which starts its thread. */
  readonly prompt: string;
  /** What it runs, when that's not what its thread's parent runs. */
  readonly model: string | null;
  readonly effort: Effort | null;
}

/** What's new of a running subagent. */
export interface SubagentChange {
  readonly model?: string;
  readonly progress?: string;
  readonly usage?: SubagentUsage | null;
}

/**
 * What's said of a subagent, whatever turn runs by then, as one may run on past the turn that
 * started it (docs/chat.md 4.5.10). `key` is the provider's own stable name for it, and
 * `parentKey` the subagent's that started it, if one did.
 */
export type SubagentEvent =
  | {
    readonly type: "subagent.started";
    readonly key: string;
    readonly parentKey: string | null;
    readonly subagent: SubagentStart;
  }
  | { readonly type: "subagent.changed"; readonly key: string; readonly change: SubagentChange }
  | { readonly type: "subagent.event"; readonly key: string; readonly event: ItemEvent }
  | {
    readonly type: "subagent.ended";
    readonly key: string;
    readonly outcome: Outcome;
    readonly summary: string | null;
    readonly usage: SubagentUsage | null;
  };

/**
 * What a session reports. A turn's events all come before its `turn.finished`; a subagent's
 * come whenever, a subagent's own timeline among them.
 */
export type DriverEvent =
  | ItemEvent
  | SubagentEvent
  /** The mode, model and conversation id the session runs with, as the provider names them. */
  | {
    readonly type: "session.ready";
    readonly mode: Mode | null;
    readonly model: string | null;
    readonly sessionId?: string;
  }
  /** A title the provider generated for the conversation, applied while the title is a seed. */
  | { readonly type: "thread.title"; readonly title: string }
  | { readonly type: "turn.started"; readonly promptId: string }
  /** The agent started a turn no prompt asked for, as a subagent finished: it runs from now. */
  | { readonly type: "turn.adopted" }
  /** How many tasks the agent has running in the background now, which it goes on from as they
   * end: shells, Monitors, whatever isn't a subagent, as `subagent.*` says those. None once its
   * process ends. */
  | { readonly type: "background"; readonly tasks: number }
  | { readonly type: "usage"; readonly usage: Usage }
  /** What a response said of the account's subscription limits, whatever turn runs. */
  | { readonly type: "limits"; readonly limits: AccountLimits }
  /** Updated snapshot of a swarm coordinated from this chat. */
  | { readonly type: "swarm"; readonly swarm: Swarm }
  /** Updated list of structured Markdown artifacts written by this chat. */
  | { readonly type: "artifacts"; readonly artifacts: readonly Artifact[] }
  /** Updated Orchestrator planner/executor state for this chat. */
  | { readonly type: "orchestrator"; readonly orchestrator: Orchestrator }
  /** Something the agent stopped at for the person without waiting, as a plan: the next
   * message answers it (C14). What the agent waits on comes through `SessionSink.ask`. */
  | { readonly type: "request"; readonly request: RequestPayload }
  | {
    readonly type: "turn.finished";
    readonly outcome: Outcome;
    readonly failure: Failure | null;
    readonly usage: Usage | null;
  }
  | {
    readonly type: "session.ended";
    readonly error: string | null;
    readonly resetSession?: boolean;
  };

/** What a call of the progress tool got: the whole plan and notes, or why it changed nothing. */
export interface PlanAnswer {
  readonly refused: boolean;
  readonly text: string;
}

/** The chat's plan, kept with Koyo's progress tool or an agent's checklist (docs/chat.md 5.5). */
export interface PlanSink {
  readonly update: (input: unknown) => Promise<PlanAnswer>;
  readonly sync: (entries: readonly ChecklistEntry[]) => void;
  readonly current: () => Plan | null;
}

/** Where a session reports to. */
export interface SessionSink {
  readonly event: (event: DriverEvent) => void;
  /**
   * Asks the person; `signal` aborts when the agent stops waiting. `bySubagent` when a subagent
   * asks, which it may with no turn running, and whose asking a turn's end doesn't end.
   */
  readonly ask: (
    request: RequestPayload,
    signal: AbortSignal,
    bySubagent: boolean,
  ) => Promise<Response>;
  readonly plan: PlanSink;
}

/**
 * One live conversation. Its methods return once their work is asked for, never once the
 * agent has acted on it: what follows arrives on the sink.
 */
export interface ProviderSession {
  /** Starts a turn; one runs at a time. */
  readonly start: (turn: TurnInput) => void;
  /** Adds a message to the running turn; false when none runs anymore. */
  readonly steer: (turn: TurnInput) => boolean;
  readonly interrupt: () => Promise<void>;
  /** Asks subagent `key` to stop: its `subagent.ended` says when it has, whatever else happens. */
  readonly stopSubagent: (key: string) => void;
  /**
   * Takes a change, applied before the next turn starts, or says at once that the session
   * must be opened again to take it, so the turn the same step starts never runs on the old
   * settings. A change that fails to apply is the session's own to recover from.
   */
  readonly configure: (change: SessionChange) => "applied" | "reopen";
  /** Ends the session's process now, and with it a turn that wouldn't stop. */
  readonly kill: () => void;
  readonly close: () => Promise<void>;
}

/**
 * A provider's chats in Koyo's chat view, which the host runs turn by turn: what they support,
 * and the sessions, rewinds and titles the host asks of the provider for them.
 */
export interface ChatView {
  readonly capabilities: Capabilities;
  /**
   * Whether its sessions tell the agent a chat's brief after its own system prompt
   * (`SessionSpec.brief`); a chat with a brief is refused where they don't.
   */
  readonly briefs: boolean;
  /** Whether the host mints a conversation id before the first turn; false when the agent does. */
  readonly clientMintsSessionId: boolean;
  /**
   * What the provider offers in `cwd`; its default mode and model are the provider's own
   * settings'. Without `commands` it doesn't start the provider to learn the folder's.
   */
  readonly catalog: (cwd: string, commands?: boolean) => Promise<Catalog>;
  readonly open: (spec: SessionSpec, sink: SessionSink) => ProviderSession;
  /**
   * The entry of conversation `sessionId` right before the prompt `promptId`, or `null` when that
   * started it; refuses when the conversation doesn't have it.
   */
  readonly entryBefore: (
    sessionId: string,
    cwd: string,
    promptId: string,
  ) => Promise<string | null>;
  /**
   * What putting the files of conversation `sessionId` back as they were when `promptId` was sent
   * would change, changing nothing; `null` when the provider has no record of them then.
   */
  readonly filesAt: (
    sessionId: string,
    cwd: string,
    promptId: string,
  ) => Promise<FileChanges | null>;
  /** Puts them back; refuses when it can't. */
  readonly restoreFiles: (sessionId: string, cwd: string, promptId: string) => Promise<void>;
  /**
   * The model's reply when asked for a short title for a chat that starts with `prompt`, as
   * it came, if one came; the actor makes the title of it (docs/chat.md 4.5.7).
   */
  readonly title: (prompt: string, cwd: string) => Promise<string | undefined>;
  /**
   * What Koyo adds to the instructions of a chat it runs on the provider, under Koyo's settings
   * as the provider follows them; `null` when it adds none.
   */
  readonly instructions: () => string | null;
  readonly fork?: ((sessionId: string, cwd: string) => Promise<string>) | undefined;
}

/**
 * The files a provider keeps a conversation in, which go with a chat when its worktree moves to
 * another host or into or out of a container (docs/hosts.md 5.1, docs/cloud.md 5), each by its
 * path from the folder the provider keeps the conversations of the worktree's folder in, all in
 * the worktree's place.
 */
export interface Conversations {
  /** The folder the provider keeps the conversations of the folder of `place` in, there. */
  readonly folder: (place: Place) => Promise<string>;
  /** The files of conversation `id` there, its transcript first; none when it has none there. */
  readonly files: (place: Place, id: string) => Promise<string[]>;
  /** Whether `path` names a file of conversation `id`, and one under the folder. */
  readonly owns: (id: string, path: string) => boolean;
  /** Removes conversation `id`'s files from the folder of `place`'s, there. */
  readonly remove: (place: Place, id: string) => Promise<void>;
}

/**
 * An agent Koyo runs chats on: its chats run in Koyo's chat view (`chatView`), in its own CLI
 * in one of Koyo's terminals (`cli`), or either, as the person sets.
 */
export interface Provider {
  readonly id: ProviderId;
  /** Takes Koyo's settings, each time they change. */
  readonly setConfig: (config: Config) => void;
  readonly status: (refresh: boolean) => Promise<ProviderReport>;
  /** Its chats in Koyo's chat view; `null` for a provider whose chats run in its own CLI only. */
  readonly chatView: ChatView | null;
  /** Its own CLI as a chat; a provider without one runs its chats in Koyo's chat view only. */
  readonly cli?: ProviderCli;
  /**
   * Its conversations' files, which a chat's next session resumes from on the host its worktree
   * moves to; a provider without them starts a new conversation there.
   */
  readonly conversations?: Conversations;
}

/** The error returned when a requested provider isn't registered on the host. */
export function noProvider(id: ProviderId | null): HostError {
  const named = id === null ? "" : ` \`${id}\``;
  return new HostError("provider_unavailable", `Koyo has no provider${named}.`);
}

/** Error returned when a chat in Koyo's chat view is asked of a CLI-only provider. */
export function noChatView(id: ProviderId): HostError {
  return new HostError(
    "provider_unavailable",
    `\`${id}\` runs its chats in its own CLI only, in one of Koyo's terminals.`,
  );
}

/** Error returned when a chat with a brief is asked of a provider that doesn't support briefs. */
export function noBrief(id: ProviderId): HostError {
  return new HostError(
    "provider_unavailable",
    `\`${id}\` can't tell its agent what a chat was created to do, so it can't take a chat `
    + "with a brief.",
  );
}

/** A chat view of which everything asked fails with `refusal`. */
export function refusingChatView(refusal: HostError): ChatView {
  const reject = async (): Promise<never> => await Promise.reject(refusal);
  return {
    capabilities: NO_CAPABILITIES,
    briefs: false,
    clientMintsSessionId: false,
    catalog: reject,
    open: () => { throw refusal; },
    entryBefore: reject,
    filesAt: reject,
    restoreFiles: reject,
    title: reject,
    instructions: () => null,
  };
}
