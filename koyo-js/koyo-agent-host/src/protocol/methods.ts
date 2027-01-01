import { z } from "zod";

import type { Brief } from "./brief";
import { CliPreferences, type CliStatus } from "./cli";
import {
  type Beside,
  type Effort,
  type Item,
  Mode,
  ProviderId,
  type Request,
  type Run,
  type Thread,
} from "./model";

/**
 * What a client of the host says it is, as its session opens: Koyo's app on a Mac, the one kind
 * whose windows show chats; Koyo on a phone; a service of Koyo's own, as the workspace service
 * moving a worktree's chats; Koyo's command line; a test; or a client that said none it knows,
 * which is no app.
 */
export type ClientKind = "app" | "mobile" | "koyo" | "cli" | "test" | "other";

/**
 * What going back to a message would do to the files the chat changed since (C11): the files,
 * from the chat's folder, and the lines; and what stands in the way of it, if anything does.
 */
export interface FilesBack {
  readonly files: string[];
  readonly insertions: number;
  readonly deletions: number;
  readonly blocked: string | null;
}

/** The person's preferences for the agents (`SetPreferences`). */
export const Preferences = z.object({
  /** The mode a chat that names none runs in; `null` leaves it to the provider's settings. */
  defaultMode: Mode.nullable().default(null),
  /** Whether a chat's session has Koyo's tools: the host's own `koyo mcp` as an MCP server. */
  koyoTools: z.boolean().default(false),
  /** Whether a chat's agent keeps a plan with Koyo's progress tool (docs/chat.md 5.5). */
  progress: z.boolean().default(false),
  /**
   * Whether Koyo adds its own instructions to a chat's, in Koyo's chat view and in a provider's
   * own CLI alike; off, a chat has only its agent's and the person's.
   */
  instructions: z.boolean().default(true),
  /** What the person chose for each provider's own CLI; one not named starts as it comes. */
  cli: z.record(ProviderId, CliPreferences).default({}),
});
export type Preferences = z.infer<typeof Preferences>;

/** What a provider's conversations support, used by the app to enable or hide matching controls. */
export interface ProviderCapabilities {
  readonly steer: boolean;
  readonly resume: boolean;
  readonly images: boolean;
  readonly compact: boolean;
  readonly plan: boolean;
  readonly rewind: boolean;
  readonly restoreFiles: boolean;
  readonly subagents: boolean;
  readonly fork: boolean;
  readonly multimodal: boolean;
}

export const AntigravityAuthMethod = z.enum([
  "oauth_personal",
  "oauth_business",
  "gemini_api_key",
  "agent_platform",
]);
export type AntigravityAuthMethod = z.infer<typeof AntigravityAuthMethod>;

/** Non-secret configuration for an isolated Antigravity profile selected manually by the user. */
export const AntigravityProfileConfig = z.object({
  id: z.string().min(1),
  dir: z.string().min(1),
  authMethod: AntigravityAuthMethod.nullable().default(null),
  gcpProject: z.string().min(1).nullable().default(null),
  gcpLocation: z.string().min(1).nullable().default(null),
});
export type AntigravityProfileConfig = z.infer<typeof AntigravityProfileConfig>;

/**
 * How a provider's chats run in Koyo's chat view: what they support, and what Koyo adds to their
 * instructions under Koyo's settings as they are, whether its instructions are on or off, `null`
 * when it adds none.
 */
export interface ChatViewStatus {
  readonly capabilities: ProviderCapabilities;
  readonly instructions: string | null;
}

/** Whether a provider can run. */
export type ProviderState = "ready" | "missing" | "signed_out" | "error";

export interface ProviderStatus {
  readonly provider: ProviderId;
  readonly name: string;
  readonly state: ProviderState;
  readonly executable: string | null;
  readonly version: string | null;
  readonly account: { readonly email: string | null; readonly plan: string | null } | null;
  readonly message: string | null;
  readonly authMethod: string | null;
  readonly installCommand: string | null;
  readonly signInCommand: string | null;
  /** How its chats run in Koyo's chat view; `null` for one whose chats run in its own CLI only. */
  readonly chatView: ChatViewStatus | null;
  /** How its chats run in its own CLI; `null` while they can't. */
  readonly cli: CliStatus | null;
}

export interface Model {
  readonly id: string;
  readonly name: string;
  readonly label: string;
  readonly runs: string | null;
  readonly efforts: Effort[];
  readonly fast: boolean;
  readonly auto: boolean;
  readonly contextWindows?: readonly number[];
}

export interface Command {
  readonly name: string;
  readonly description: string;
  readonly argumentHint: string | null;
}

export interface Catalog {
  readonly models: Model[];
  readonly commands: Command[];
  /** The mode a chat that names none runs in, from the provider's settings. */
  readonly defaultMode: Mode | null;
  /**
   * The model a chat that names none runs on, from the provider's settings: a listed model's
   * id when one runs it, else what the settings name; null when they name none, and the first
   * model, which the provider recommends, runs.
   */
  readonly defaultModel: string | null;
}

/** Runs with their timeline entries and requests. */
export interface Rows {
  readonly runs: Run[];
  readonly items: Item[];
  readonly requests: Request[];
}

/**
 * A thread with its latest runs' rows, or with the rows changed after `sinceSeq`, and what its
 * agent runs beside its turn.
 */
export interface ThreadSnapshot extends Rows {
  readonly thread: Thread;
  readonly beside: Beside;
}

/** `auto` starts a turn, or steers the running one; `queue` waits for it to end. */
export type Delivery = "auto" | "queue";

export type Delivered = "started" | "queued" | "steered";

/** A chat to make (`CreateThread`). */
export interface CreateParams {
  readonly cwd: string;
  /** `null` is the host's first provider. */
  readonly provider: ProviderId | null;
  readonly model: string | null;
  readonly effort: Effort | null;
  readonly fast: boolean;
  readonly permission: Mode | null;
  readonly plan: boolean;
  readonly brief: Brief | null;
  readonly additionalDirectories?: readonly string[];
  readonly agent?: string | null;
  readonly contextWindow?: number | null;
}

/** A change to a chat (`UpdateThread`): what's left out stays as it is; `null` clears it. */
export interface ThreadChange {
  readonly title?: string | undefined;
  readonly model?: string | null | undefined;
  readonly effort?: Effort | null | undefined;
  readonly fast?: boolean | undefined;
  readonly permission?: Mode | null | undefined;
  readonly plan?: boolean | undefined;
  readonly contextWindow?: number | null | undefined;
}
