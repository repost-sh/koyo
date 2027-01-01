import { z } from "zod";

const Meta = z.record(z.string(), z.unknown());
export type Meta = z.infer<typeof Meta>;

export const JsonRpcId = z.union([z.int(), z.string()]);
export type JsonRpcId = z.infer<typeof JsonRpcId>;

export const JsonRpcError = z.object({
  code: z.int(),
  message: z.string(),
  data: z.unknown().optional(),
});
export type JsonRpcError = z.infer<typeof JsonRpcError>;

export const JsonRpcMessage = z.object({
  jsonrpc: z.literal("2.0").optional(),
  id: JsonRpcId.optional(),
  method: z.string().optional(),
  params: z.unknown().optional(),
  result: z.unknown().optional(),
  error: JsonRpcError.optional(),
});
export type JsonRpcMessage = z.infer<typeof JsonRpcMessage>;

export const TextBlock = z.object({ type: z.literal("text"), text: z.string() });
export const ImageBlock = z.object({
  type: z.literal("image"),
  mimeType: z.string(),
  data: z.string(),
});
export const AudioBlock = z.object({
  type: z.literal("audio"),
  mimeType: z.string(),
  data: z.string(),
});
export const ResourceLinkBlock = z.object({
  type: z.literal("resource_link"),
  uri: z.string(),
  name: z.string().optional(),
  description: z.string().nullish(),
});
export const ResourceBlock = z.object({
  type: z.literal("resource"),
  resource: z.object({
    uri: z.string(),
    mimeType: z.string().optional(),
    text: z.string().optional(),
    blob: z.string().optional(),
  }),
});

const KnownContentBlock = z.discriminatedUnion("type", [
  TextBlock,
  ImageBlock,
  AudioBlock,
  ResourceLinkBlock,
  ResourceBlock,
]);
const UnknownContentBlock = z.object({ type: z.string() })
  .transform((): { readonly type: "unknown" } => ({ type: "unknown" }));
export const ContentBlock = z.union([KnownContentBlock, UnknownContentBlock]);
export type ContentBlock = z.infer<typeof ContentBlock>;

export const ToolCallDiff = z.object({
  type: z.literal("diff"),
  path: z.string(),
  oldText: z.string().nullish(),
  newText: z.string(),
});
export type ToolCallDiff = z.infer<typeof ToolCallDiff>;

const KnownToolCallContent = z.discriminatedUnion("type", [
  z.object({ type: z.literal("content"), content: ContentBlock }),
  ToolCallDiff,
  z.object({ type: z.literal("terminal"), terminalId: z.string() }),
]);
const UnknownToolCallContent = z.object({ type: z.string() })
  .transform((): { readonly type: "unknown" } => ({ type: "unknown" }));
export const ToolCallContent = z.union([KnownToolCallContent, UnknownToolCallContent]);
export type ToolCallContent = z.infer<typeof ToolCallContent>;

export const ToolCallLocation = z.object({
  path: z.string(),
  line: z.int().nullish(),
});
export type ToolCallLocation = z.infer<typeof ToolCallLocation>;

export const ToolCallPayload = z.object({
  toolCallId: z.string(),
  title: z.string().nullish(),
  kind: z.string().nullish(),
  status: z.string().nullish(),
  rawInput: z.unknown().optional(),
  rawOutput: z.unknown().optional(),
  content: z.array(ToolCallContent).optional(),
  locations: z.array(ToolCallLocation).optional(),
  _meta: Meta.optional(),
});
export type ToolCallPayload = z.infer<typeof ToolCallPayload>;

export const ConfigOptionValue = z.object({
  value: z.string(),
  name: z.string(),
  description: z.string().nullish(),
});
export type ConfigOptionValue = z.infer<typeof ConfigOptionValue>;

export const ConfigOptionGroup = z.object({
  group: z.string(),
  name: z.string(),
  options: z.array(ConfigOptionValue),
});
export type ConfigOptionGroup = z.infer<typeof ConfigOptionGroup>;

export const ConfigOption = z.object({
  id: z.string(),
  name: z.string().optional(),
  description: z.string().nullish(),
  category: z.string().nullish(),
  type: z.string().optional(),
  currentValue: z.string().nullish(),
  options: z.array(z.union([ConfigOptionValue, ConfigOptionGroup])).optional(),
});
export type ConfigOption = z.infer<typeof ConfigOption>;

export const SessionModeInfo = z.object({
  id: z.string(),
  name: z.string(),
  description: z.string().nullish(),
});

export const SessionModes = z.object({
  currentModeId: z.string().optional(),
  availableModes: z.array(SessionModeInfo).optional(),
});
export type SessionModes = z.infer<typeof SessionModes>;

export const SessionModels = z.object({
  currentModelId: z.string().optional(),
  availableModels: z.array(z.object({
    modelId: z.string(),
    name: z.string(),
    description: z.string().nullish(),
    _meta: Meta.optional(),
  })).optional(),
});
export type SessionModels = z.infer<typeof SessionModels>;

export const AuthMethod = z.object({
  id: z.string(),
  name: z.string(),
  description: z.string().nullish(),
  _meta: Meta.optional(),
});
export type AuthMethod = z.infer<typeof AuthMethod>;

export const InitializeResult = z.object({
  protocolVersion: z.union([z.int(), z.string()]),
  agentInfo: z.object({
    name: z.string(),
    title: z.string().nullish(),
    version: z.string().nullish(),
  }).optional(),
  agentCapabilities: z.object({
    loadSession: z.boolean().optional(),
    promptCapabilities: z.object({
      image: z.boolean().optional(),
      audio: z.boolean().optional(),
      embeddedContext: z.boolean().optional(),
    }).optional(),
    sessionCapabilities: z.object({
      resume: z.record(z.string(), z.unknown()).optional(),
      list: z.record(z.string(), z.unknown()).optional(),
      close: z.record(z.string(), z.unknown()).optional(),
      fork: z.record(z.string(), z.unknown()).optional(),
      additionalDirectories: z.record(z.string(), z.unknown()).optional(),
    }).optional(),
    mcpCapabilities: z.object({
      http: z.boolean().optional(),
      sse: z.boolean().optional(),
    }).optional(),
    _meta: Meta.optional(),
  }).optional(),
  authMethods: z.array(AuthMethod).optional(),
  _meta: Meta.optional(),
});
export type InitializeResult = z.infer<typeof InitializeResult>;

export const SessionResumeResult = z.object({
  configOptions: z.array(ConfigOption).optional(),
  modes: SessionModes.optional(),
  models: SessionModels.optional(),
  _meta: Meta.optional(),
});
export type SessionResumeResult = z.infer<typeof SessionResumeResult>;

export const SessionNewResult = SessionResumeResult.extend({
  sessionId: z.string().min(1),
});
export type SessionNewResult = z.infer<typeof SessionNewResult>;

export const SetConfigOptionResult = z.object({
  configOptions: z.array(ConfigOption).optional(),
});
export type SetConfigOptionResult = z.infer<typeof SetConfigOptionResult>;

export const TokenUsage = z.object({
  inputTokens: z.number().nonnegative().optional(),
  outputTokens: z.number().nonnegative().optional(),
  cachedReadTokens: z.number().nonnegative().optional(),
  cachedWriteTokens: z.number().nonnegative().optional(),
  thoughtTokens: z.number().nonnegative().optional(),
  totalTokens: z.number().nonnegative().optional(),
});
export type TokenUsage = z.infer<typeof TokenUsage>;

export const PromptResult = z.object({
  stopReason: z.string(),
  usage: TokenUsage.optional(),
  _meta: Meta.optional(),
});
export type PromptResult = z.infer<typeof PromptResult>;

export const PlanEntry = z.object({
  content: z.string(),
  status: z.string(),
  priority: z.string().optional(),
});
export type PlanEntry = z.infer<typeof PlanEntry>;

export const AvailableCommand = z.object({
  name: z.string().min(1),
  description: z.string().optional(),
  input: z.object({ hint: z.string().optional() }).nullish(),
});
export type AvailableCommand = z.infer<typeof AvailableCommand>;

export const UsageUpdate = z.object({
  sessionUpdate: z.literal("usage_update"),
  used: z.number().nonnegative().optional(),
  size: z.number().nonnegative().optional(),
  cost: z.object({ amount: z.number().nonnegative(), currency: z.string().optional() }).nullish(),
  usage: TokenUsage.optional(),
  _meta: Meta.optional(),
});
export type UsageUpdate = z.infer<typeof UsageUpdate>;

const KnownSessionUpdate = z.discriminatedUnion("sessionUpdate", [
  z.object({ sessionUpdate: z.literal("agent_message_chunk"), content: ContentBlock }),
  z.object({ sessionUpdate: z.literal("agent_thought_chunk"), content: ContentBlock }),
  z.object({ sessionUpdate: z.literal("user_message_chunk"), content: ContentBlock }),
  ToolCallPayload.extend({ sessionUpdate: z.literal("tool_call") }),
  ToolCallPayload.extend({ sessionUpdate: z.literal("tool_call_update") }),
  z.object({ sessionUpdate: z.literal("plan"), entries: z.array(PlanEntry) }),
  z.object({
    sessionUpdate: z.literal("config_option_update"),
    configOptions: z.array(ConfigOption),
  }),
  z.object({ sessionUpdate: z.literal("current_mode_update"), currentModeId: z.string() }),
  z.object({
    sessionUpdate: z.literal("available_commands_update"),
    availableCommands: z.array(AvailableCommand),
  }),
  z.object({
    sessionUpdate: z.literal("session_info_update"),
    title: z.string().nullish(),
    updatedAt: z.string().nullish(),
    _meta: Meta.optional(),
  }),
  UsageUpdate,
]);

const UnknownSessionUpdate = z.object({ sessionUpdate: z.string() })
  .transform((): { readonly sessionUpdate: "unknown" } => ({ sessionUpdate: "unknown" }));

export const SessionUpdate = z.union([KnownSessionUpdate, UnknownSessionUpdate]);
export type SessionUpdate = z.infer<typeof SessionUpdate>;

export const SessionUpdateParams = z.object({
  sessionId: z.string(),
  update: SessionUpdate,
});
export type SessionUpdateParams = z.infer<typeof SessionUpdateParams>;

export const PermissionOption = z.object({
  optionId: z.string(),
  name: z.string(),
  kind: z.string(),
  _meta: Meta.optional(),
});
export type PermissionOption = z.infer<typeof PermissionOption>;

export const RequestPermissionParams = z.object({
  sessionId: z.string(),
  toolCall: ToolCallPayload,
  options: z.array(PermissionOption),
});
export type RequestPermissionParams = z.infer<typeof RequestPermissionParams>;

export const ElicitChoice = z.object({
  const: z.string(),
  title: z.string().optional(),
  description: z.string().optional(),
});
export type ElicitChoice = z.infer<typeof ElicitChoice>;

export const ElicitProperty = z.object({
  type: z.string().optional(),
  title: z.string().optional(),
  description: z.string().optional(),
  enum: z.array(z.string()).optional(),
  oneOf: z.array(ElicitChoice).optional(),
  items: z.object({
    type: z.string().optional(),
    enum: z.array(z.string()).optional(),
    anyOf: z.array(ElicitChoice).optional(),
    oneOf: z.array(ElicitChoice).optional(),
  }).optional(),
});
export type ElicitProperty = z.infer<typeof ElicitProperty>;

export const ElicitParams = z.object({
  message: z.string(),
  requestedSchema: z.object({
    type: z.string().optional(),
    properties: z.record(z.string(), ElicitProperty).optional(),
    required: z.array(z.string()).optional(),
  }).optional(),
});
export type ElicitParams = z.infer<typeof ElicitParams>;

/** ACP stdio MCP server configuration passed on `session/new` and `session/resume`. */
export interface AcpMcpServer {
  readonly name: string;
  readonly command: string;
  readonly args: readonly string[];
  readonly env: readonly { readonly name: string; readonly value: string }[];
}

/** Flattens flat or grouped ACP config option choices into an ordered list of values. */
export function flattenConfigValues(option: ConfigOption): ConfigOptionValue[] {
  const result: ConfigOptionValue[] = [];
  for (const entry of option.options ?? []) {
    if ("options" in entry) {
      result.push(...entry.options);
    } else {
      result.push(entry);
    }
  }
  return result;
}

const REPLAY_IGNORED = new Set([
  "user_message_chunk",
  "agent_message_chunk",
  "agent_thought_chunk",
  "tool_call",
  "tool_call_update",
  "plan",
  "usage_update",
]);

const UpdateTag = z.object({
  update: z.object({ sessionUpdate: z.string() }),
});

/** Cheap pre-parse check for historical timeline events skipped during `session/load` replay. */
export function isReplayTimelineUpdate(params: unknown): boolean {
  const parsed = UpdateTag.safeParse(params);
  return parsed.success && REPLAY_IGNORED.has(parsed.data.update.sessionUpdate);
}

/** Whether `id` can run fast: its Grok `modelOptions`, else a session `fast` option. */
export function modelHasFast(
  id: string,
  options: readonly ConfigOption[],
  legacy: SessionModels | undefined,
): boolean {
  const models = legacy?.availableModels ?? [];
  const anyListed = models.some((entry) => Array.isArray(entry._meta?.["modelOptions"]));
  if (anyListed) {
    const listed = models.find((entry) => entry.modelId === id)?._meta?.["modelOptions"];
    return Array.isArray(listed) && listed.some((entry) => fastOptionId(entry) === "fast");
  }
  return options.some((opt) => opt.id === "fast");
}

function fastOptionId(entry: unknown): string | undefined {
  if (typeof entry !== "object" || entry === null || !("id" in entry)) {
    return undefined;
  }
  return typeof entry.id === "string" ? entry.id : undefined;
}
