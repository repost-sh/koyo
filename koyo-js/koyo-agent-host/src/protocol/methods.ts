import { z } from "zod";

import { Brief } from "./brief";
import { cliMethods, CliPreferences, CliStatus } from "./cli";
import { RequestId, RunId, ThreadId } from "./ids";
import {
  Attachment,
  Beside,
  Effort,
  Item,
  Mode,
  Piece,
  Prompt,
  ProviderId,
  Request,
  Response,
  Run,
  Thread,
  ThreadSummary,
} from "./model";
import { moveMethods } from "./moves";
import { pipeMethods, windowMethods } from "./pipes";

const Empty = z.object({});
/** The host's version (C9), its build's: an app meeting another restarts it, or asks to. */
const Version = z.int().positive();
/** The protocol's number (docs/remote.md 5.5): a client and a host work together if it's one. */
const Protocol = z.int().nonnegative();
/** A release of Koyo, as `0.2.0`. */
const Release = z.string().min(1);
const ThreadParams = z.object({ threadId: ThreadId });

/**
 * What a client of the host says it is, in the words the terminal daemon's clients say theirs:
 * `app` for Koyo's app on a Mac, the one kind whose windows show chats and call `APPS`' methods;
 * else Koyo on a phone (`mobile`), a service of Koyo's own (`koyo`), Koyo's command line (`cli`)
 * or a test. Any other is read as a client that is no app, so a newer client's hello is read and
 * told which side is behind.
 */
export const ClientKind = z.string().min(1);
export type ClientKind = z.infer<typeof ClientKind>;
const RunParams = z.object({ threadId: ThreadId, runId: RunId });
/**
 * What going back to a message would do to the files the chat changed since (C11): the files,
 * from the chat's folder, and the lines; and what stands in the way of it, if anything does.
 */
export const FilesBack = z.object({
  files: z.array(z.string()),
  insertions: z.int().nonnegative(),
  deletions: z.int().nonnegative(),
  blocked: z.string().nullable(),
});
export type FilesBack = z.infer<typeof FilesBack>;

/** The person's preferences for the agents (`preferences.set`). */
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
export const ProviderCapabilities = z.object({
  steer: z.boolean(),
  resume: z.boolean(),
  images: z.boolean(),
  compact: z.boolean(),
  plan: z.boolean(),
  rewind: z.boolean(),
  restoreFiles: z.boolean(),
  subagents: z.boolean(),
});
export type ProviderCapabilities = z.infer<typeof ProviderCapabilities>;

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
export const ChatViewStatus = z.object({
  capabilities: ProviderCapabilities,
  instructions: z.string().nullable(),
});
export type ChatViewStatus = z.infer<typeof ChatViewStatus>;

export const ProviderStatus = z.object({
  provider: ProviderId,
  name: z.string().default(""),
  state: z.enum(["ready", "missing", "signed_out", "error"]),
  executable: z.string().nullable(),
  version: z.string().nullable(),
  account: z.object({ email: z.string().nullable(), plan: z.string().nullable() }).nullable(),
  message: z.string().nullable(),
  authMethod: z.string().nullable().default(null),
  installCommand: z.string().nullable().default(null),
  signInCommand: z.string().nullable().default(null),
  /** How its chats run in Koyo's chat view; `null` for one whose chats run in its own CLI only. */
  chatView: ChatViewStatus.nullable(),
  /** How its chats run in its own CLI; `null` while they can't. */
  cli: CliStatus.nullable().default(null),
});
export type ProviderStatus = z.infer<typeof ProviderStatus>;

export const Model = z.object({
  id: z.string().min(1),
  name: z.string(),
  label: z.string(),
  runs: z.string().nullable().default(null),
  efforts: z.array(Effort),
  fast: z.boolean(),
  auto: z.boolean(),
});
export type Model = z.infer<typeof Model>;

export const Command = z.object({
  name: z.string().min(1),
  description: z.string(),
  argumentHint: z.string().nullable(),
});
export type Command = z.infer<typeof Command>;

export const Catalog = z.object({
  models: z.array(Model),
  commands: z.array(Command),
  /** The mode a chat that names none runs in, from the provider's settings. */
  defaultMode: Mode.nullable(),
  /**
   * The model a chat that names none runs on, from the provider's settings: a listed model's
   * id when one runs it, else what the settings name; null when they name none, and the first
   * model, which the provider recommends, runs.
   */
  defaultModel: z.string().nullable(),
});
export type Catalog = z.infer<typeof Catalog>;

/** Runs with their timeline entries and requests. */
export const Rows = z.object({
  runs: z.array(Run),
  items: z.array(Item),
  requests: z.array(Request),
});
export type Rows = z.infer<typeof Rows>;

/** A thread with its latest runs' rows, or with the rows changed after `sinceSeq`, and what its
 * agent runs beside its turn. */
export const ThreadSnapshot = Rows.extend({ thread: Thread, beside: Beside });
export type ThreadSnapshot = z.infer<typeof ThreadSnapshot>;

/** `auto` starts a turn, or steers the running one; `queue` waits for it to end. */
export const Delivery = z.enum(["auto", "queue"]);
export type Delivery = z.infer<typeof Delivery>;

export const Delivered = z.enum(["started", "queued", "steered"]);
export type Delivered = z.infer<typeof Delivered>;

export const methods = {
  /**
   * Always answered. A client whose protocol differs may then only call `shutdown`, and is told
   * which side is behind and the release it needs: the release of the side that's ahead.
   */
  "hello": {
    params: z.object({
      client: z.object({ kind: ClientKind }),
      protocol: Protocol,
      /** The release the client came with. */
      release: Release,
    }),
    /**
     * The host's protocol, release and version. `busy` while a run is live, a task runs in the
     * background, a request waits or another client is here (another build's app uses it), so
     * another build waits to replace it.
     */
    result: z.object({
      protocol: Protocol,
      release: Release,
      version: Version,
      pid: z.int().positive(),
      busy: z.boolean(),
    }),
  },
  "shutdown": { params: Empty, result: Empty },
  /**
   * The person's preferences for the agents, which any client of theirs may set, the last one
   * winning. The host keeps them, so one nobody has spoken to since starts with the last; before
   * any, it has the defaults. What the machine runs is the machine's own (`machine.reload`).
   */
  "preferences.set": { params: Preferences, result: Empty },
  /**
   * Has the host read its `machine.json` again: the agents' programs, the Antigravity profile and
   * how each CLI starts, which only someone on the machine writes (docs/remote.md 6.5).
   */
  "machine.reload": { params: Empty, result: Empty },
  "providers.status": {
    params: z.object({ refresh: z.boolean() }),
    result: z.array(ProviderStatus),
  },
  "catalog": {
    /**
     * `provider` null is the host's first, which the app takes until a person can choose.
     * `commands` false asks for the models and defaults alone, which never start the provider
     * in the folder: its commands are what's known of them, maybe none.
     */
    params: z.object({
      provider: ProviderId.nullable(),
      cwd: z.string().min(1),
      commands: z.boolean().optional(),
    }),
    result: Catalog,
  },
  "threads.watch": { params: Empty, result: z.array(ThreadSummary) },
  "threads.create": {
    params: z.object({
      cwd: z.string().min(1),
      provider: ProviderId.nullable(),
      model: z.string().nullable(),
      effort: Effort.nullable(),
      fast: z.boolean(),
      permission: Mode.nullable(),
      plan: z.boolean(),
      brief: Brief.nullable(),
    }),
    result: Thread,
  },
  "threads.open": {
    params: z.object({ threadId: ThreadId, sinceSeq: z.int().nonnegative().nullable() }),
    result: ThreadSnapshot,
  },
  "threads.history": {
    params: z.object({ threadId: ThreadId, before: RunId.nullable(), runs: z.int().positive() }),
    result: Rows,
  },
  "threads.close": { params: ThreadParams, result: Empty },
  "threads.update": {
    params: z.object({
      threadId: ThreadId,
      title: z.string().min(1).optional(),
      model: z.string().nullable().optional(),
      effort: Effort.nullable().optional(),
      fast: z.boolean().optional(),
      permission: Mode.nullable().optional(),
      plan: z.boolean().optional(),
    }),
    result: Thread,
  },
  /**
   * Whether a tab shows the thread, for its tab to come back with the app. A chat no tab shows
   * any more is stopped, which the answer doesn't wait for: its run as the person stops one,
   * then its session, with what runs beside the turn. A subagent's thread is its parent's work.
   */
  "threads.tab": {
    params: z.object({ threadId: ThreadId, open: z.boolean() }),
    result: Empty,
  },
  "threads.read": { params: ThreadParams, result: Empty },
  "threads.delete": { params: ThreadParams, result: Empty },
  /** What going back to before run `runId` could do to the files; none when nothing (C11). */
  "threads.filesBack": {
    params: RunParams,
    result: z.object({ filesBack: FilesBack.nullable() }),
  },
  /**
   * Goes back to before run `runId`, the files too if `restoreFiles`, and says what the person
   * said then (C11).
   */
  "threads.rewind": {
    params: z.object({ threadId: ThreadId, runId: RunId, restoreFiles: z.boolean() }),
    result: z.object({ prompt: Prompt }),
  },
  "turns.send": {
    params: z.object({ threadId: ThreadId, prompt: Prompt, delivery: Delivery }),
    result: z.object({ runId: RunId, delivered: Delivered }),
  },
  "turns.stop": {
    params: z.object({ threadId: ThreadId, force: z.boolean() }),
    result: Empty,
  },
  "turns.compact": { params: ThreadParams, result: z.object({ runId: RunId }) },
  "queue.remove": { params: RunParams, result: Empty },
  "queue.edit": {
    params: RunParams.extend({ text: z.string(), attachments: z.array(Attachment) }),
    result: Empty,
  },
  "queue.sendNow": { params: RunParams, result: z.object({ delivered: Delivered }) },
  "queue.resume": { params: ThreadParams, result: Empty },
  "requests.respond": {
    params: z.object({ threadId: ThreadId, requestId: RequestId, response: Response }),
    result: Empty,
  },
  /**
   * A piece of a file the client attaches (docs/remote.md 6.4), in order, all on one
   * connection: each upload is the client's, by the id it gave it. The last piece says what the
   * file is called and its type, and only then is it named in the attachments folder, which the
   * answer gives. A client that goes takes its unfinished uploads with it.
   */
  "attachments.write": {
    params: z.object({
      uploadId: z.uuid(),
      data: Piece,
      end: z.object({ name: z.string(), mime: z.string() }).nullable(),
    }),
    result: z.object({ attachment: Attachment.nullable() }),
  },
  /** A piece of an attachment from `offset`, and whether it reaches the file's end. */
  "attachments.read": {
    params: z.object({ file: z.string().min(1), offset: z.int().nonnegative() }),
    result: z.object({ data: Piece, end: z.boolean() }),
  },
  ...cliMethods,
  ...moveMethods,
  ...pipeMethods,
  ...windowMethods,
} satisfies Record<string, { params: z.ZodType; result: z.ZodType }>;

export type Method = keyof typeof methods;
export type Params<M extends Method> = z.infer<(typeof methods)[M]["params"]>;
export type Result<M extends Method> = z.infer<(typeof methods)[M]["result"]>;
