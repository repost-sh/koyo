import type { Catalog, Command, Model } from "../../protocol/methods";
import {
  Effort,
  type Hunk,
  type Item,
  type Mode,
  type Todo,
  type ToolFamily,
} from "../../protocol/model";
import type { ItemBody } from "../provider";
import {
  BOUND,
  bounded,
  type Fields,
  fieldsOf,
  firstLine,
  mcpParts,
  tail,
  text,
  type ToolBody,
} from "../shared/bounds";
import { imageMime, type Picture, type PreparedPrompt } from "../shared/prompts";
import { diffHunks } from "./diff";
import {
  type AvailableCommand,
  type ConfigOption,
  type ContentBlock,
  flattenConfigValues,
  modelHasFast,
  type PlanEntry,
  type SessionModels,
  type ToolCallContent,
  type ToolCallDiff,
  type ToolCallPayload,
} from "./schema";

/** Finds the ACP `configOption` controlling the model, if advertised. */
export function findModelOption(options: readonly ConfigOption[]): ConfigOption | undefined {
  return options.find((opt) => opt.category === "model" || opt.id === "model");
}

/** Finds the ACP `configOption` controlling thinking/reasoning level, if advertised. */
export function findEffortOption(options: readonly ConfigOption[]): ConfigOption | undefined {
  return options.find((opt) => opt.category === "thought_level" || opt.id === "thought_level"
    || opt.id === "reasoning_effort");
}

/** Returns a copy of `options` with `configId`'s `currentValue` updated to `value`. */
export function withOptionValue(
  options: readonly ConfigOption[], configId: string, value: string,
): ConfigOption[] {
  return options.map((opt) => (opt.id === configId ? { ...opt, currentValue: value } : opt));
}

/** Maps an ACP thought-level value to Koyo's `Effort`, or `undefined` if unsupported. */
export function effortFromAcp(value: string): Effort | undefined {
  switch (value.toLowerCase()) {
    case "low":
    case "minimal": {
      return "low";
    }
    case "medium": {
      return "medium";
    }
    case "high": {
      return "high";
    }
    case "xhigh":
    case "very_high": {
      return "xhigh";
    }
    case "max": {
      return "max";
    }
    default: {
      return undefined;
    }
  }
}

/** Finds the ACP config value matching Koyo `effort` inside `option`. */
export function acpValueForEffort(effort: Effort, option: ConfigOption): string | undefined {
  const values = flattenConfigValues(option);
  return values.find((entry) => effortFromAcp(entry.value) === effort)?.value;
}

/** Builds Koyo's `Catalog` from ACP config options, legacy models and slash commands. */
export function catalogFromAcp(input: {
  readonly configOptions?: readonly ConfigOption[] | undefined;
  readonly legacyModels?: SessionModels | undefined;
  readonly commands?: readonly AvailableCommand[] | undefined;
  readonly defaultMode?: Mode | null | undefined;
}): Catalog {
  const options = input.configOptions ?? [];
  const modelOpt = findModelOption(options);
  const effortOpt = findEffortOption(options);
  const efforts = effortsOf(effortOpt);
  const models = modelsOf(modelOpt, input.legacyModels, efforts, options);
  const defaultModel = modelOpt?.currentValue ?? input.legacyModels?.currentModelId ?? null;
  return {
    models,
    commands: commandsOf(input.commands ?? []),
    defaultMode: input.defaultMode ?? null,
    defaultModel,
  };
}

function effortsOf(option: ConfigOption | undefined): Effort[] {
  if (option === undefined) {
    return [];
  }
  const seen = new Set<Effort>();
  for (const entry of flattenConfigValues(option)) {
    const mapped = effortFromAcp(entry.value);
    if (mapped !== undefined) {
      seen.add(mapped);
    }
  }
  return [...seen];
}

function perModelEfforts(
  id: string,
  legacy: SessionModels | undefined,
  fallback: readonly Effort[],
): Effort[] {
  const available = legacy?.availableModels;
  if (available === undefined || available.length === 0) {
    return [...fallback];
  }
  const prefix = `${id}-`;
  const found = new Set<Effort>();
  let exact = false;
  for (const entry of available) {
    if (entry.modelId === id) {
      exact = true;
    } else if (entry.modelId.startsWith(prefix)) {
      const mapped = effortFromAcp(entry.modelId.slice(prefix.length));
      if (mapped !== undefined) {
        found.add(mapped);
      }
    }
  }
  if (found.size > 0) {
    return Effort.options.filter((level) => found.has(level));
  }
  return exact ? [] : [...fallback];
}

function modelsOf(
  option: ConfigOption | undefined,
  legacy: SessionModels | undefined,
  efforts: readonly Effort[],
  options: readonly ConfigOption[],
): Model[] {
  const entries = option === undefined
    ? (legacy?.availableModels ?? []).map((entry) => ({ id: entry.modelId, name: entry.name }))
    : flattenConfigValues(option).map((entry) => ({ id: entry.value, name: entry.name }));
  return entries.map(({ id, name }) => ({
    id,
    name,
    label: name,
    runs: null,
    efforts: option === undefined ? [...efforts] : perModelEfforts(id, legacy, efforts),
    fast: modelHasFast(id, options, legacy),
    auto: false,
  }));
}

/** Maps ACP `availableCommands` into Koyo slash `Command` entries. */
export function commandsOf(commands: readonly AvailableCommand[]): Command[] {
  return commands.map((command) => ({
    name: command.name,
    description: command.description ?? "",
    argumentHint: command.input?.hint ?? null,
  }));
}

/** Extracts the displayable tool name from an ACP `ToolCallPayload`. */
export function toolNameOf(call: ToolCallPayload): string | undefined {
  const metaName = call._meta?.["toolName"];
  if (typeof metaName === "string" && metaName !== "") {
    return metaName;
  }
  const { title } = call;
  return typeof title === "string" && title !== "" ? title : undefined;
}

/** Whether `server` names Koyo's session MCP server (plain `koyo` or `agy acp`'s `koyo_<8hex>`). */
export function isKoyoMcpServer(server: string): boolean {
  return server === "koyo" || /^koyo_[0-9a-f]{8}$/u.test(server);
}

/** Extracts an MCP `{ server, tool }` pair from tool metadata or name, if it is an MCP call. */
export function mcpTarget(
  call: ToolCallPayload,
  name: string,
): { readonly server: string; readonly tool: string } | undefined {
  const parts = mcpParts(name);
  if (parts !== undefined) {
    return parts;
  }
  const metaServer = call._meta?.["mcpServer"];
  if (typeof metaServer === "string" && metaServer !== "") {
    return { server: metaServer, tool: name };
  }
  const colon = /^([a-z0-9_-]+):([a-z0-9_-]+)$/u.exec(name);
  return colon?.[1] !== undefined && isKoyoMcpServer(colon[1]) && colon[2] !== undefined
    ? { server: colon[1], tool: colon[2] }
    : undefined;
}

/** Extracts a shell command string from raw tool input fields. */
export function commandOf(fields: Fields): string | undefined {
  return text(fields, "command") ?? text(fields, "cmd");
}

/** Extracts a file path from raw tool input fields. */
export function filePathOf(fields: Fields): string | undefined {
  return text(fields, "file_path") ?? text(fields, "path") ?? text(fields, "TargetFile");
}

/** Extracts all ACP `diff` blocks from a tool call's content list. */
export function diffEntries(content: readonly ToolCallContent[] | undefined): ToolCallDiff[] {
  const found: ToolCallDiff[] = [];
  for (const entry of content ?? []) {
    if (entry.type === "diff") {
      found.push(entry);
    }
  }
  return found;
}

/** Maps an ACP tool kind and name to Koyo's `ToolFamily`. */
export function toolFamily(
  kind: string | null | undefined,
  name: string,
  call?: ToolCallPayload,
): ToolFamily {
  if (name.startsWith("mcp__") || (call !== undefined && mcpTarget(call, name) !== undefined)) {
    return "mcp";
  }
  switch (kind ?? "") {
    case "execute": {
      return "command";
    }
    case "read": {
      return "read";
    }
    case "edit":
    case "delete":
    case "move": {
      return "edit";
    }
    case "search": {
      return "search";
    }
    case "fetch": {
      return "web";
    }
    case "think": {
      return "other";
    }
    default: {
      return familyByName(name);
    }
  }
}

function familyByName(name: string): ToolFamily {
  const lower = name.toLowerCase();
  if (lower.includes("shell") || lower.includes("bash") || lower.includes("terminal")
    || lower.includes("command")) {
    return "command";
  }
  if (lower.includes("edit") || lower.includes("write") || lower.includes("replace")) {
    return "edit";
  }
  if (lower.includes("read") || lower.includes("view")) {
    return "read";
  }
  if (lower.includes("search") || lower.includes("grep") || lower.includes("glob")
    || lower.includes("find")) {
    return "search";
  }
  if (lower.includes("web") || lower.includes("fetch") || lower.includes("url")) {
    return "web";
  }
  return "other";
}

/** Extracts text from an ACP `ContentBlock`, if present. */
export function blockText(block: ContentBlock): string {
  switch (block.type) {
    case "text": { return block.text; }
    case "resource": { return block.resource.text ?? ""; }
    case "image":
    case "audio":
    case "resource_link":
    case "unknown": { return ""; }
  }
}

/** Converts an ACP `tool_call` or `tool_call_update` into a Koyo `ToolBody` and `ItemStatus`. */
export function mapToolCall(
  call: ToolCallPayload,
  previous?: ToolBody,
  declined = false,
): { readonly body: ToolBody; readonly status: Item["status"] } {
  const prev = previous?.payload;
  const rawName = toolNameOf(call) ?? prev?.name ?? "Tool";
  const hasKind = call.kind !== undefined && call.kind !== null;
  const family = hasKind || prev === undefined
    ? toolFamily(call.kind, rawName, call)
    : prev.family;
  const input = call.rawInput === undefined ? (prev?.input ?? null) : bounded(call.rawInput);
  const files = [...new Set([...(prev?.files ?? []), ...extractFiles(call)])];
  const label = toolLabel(call, rawName, files, prev?.label);
  const patch = extractPatch(call.content) ?? prev?.patch ?? null;
  const output = extractOutput(call.content, call.rawOutput) ?? prev?.output ?? null;
  const exitCode = family === "command"
    ? extractExitCode(call.rawOutput, call.status) ?? prev?.exitCode ?? null
    : null;
  const server = mcpTarget(call, rawName)?.server ?? prev?.server ?? null;
  return {
    body: {
      kind: "tool",
      payload: {
        name: rawName, family, label, input, output, exitCode, patch, files, server, images: [],
      },
    },
    status: declined ? "declined" : itemStatusOf(call.status),
  };
}

function toolLabel(
  call: ToolCallPayload,
  name: string,
  files: readonly string[],
  previous: string | undefined,
): string {
  if (call.title !== null && call.title !== undefined && call.title !== "") {
    return firstLine(call.title);
  }
  const command = commandOf(fieldsOf(call.rawInput));
  return command === undefined ? (previous ?? files[0] ?? firstLine(name)) : firstLine(command);
}

function extractFiles(call: ToolCallPayload): string[] {
  const found: string[] = [];
  for (const location of call.locations ?? []) {
    found.push(location.path);
  }
  for (const diff of diffEntries(call.content)) {
    found.push(diff.path);
  }
  const path = filePathOf(fieldsOf(call.rawInput));
  if (path !== undefined) {
    found.push(path);
  }
  return found;
}

function extractPatch(content: readonly ToolCallContent[] | undefined): Hunk[] | null {
  const diffs = diffEntries(content);
  if (diffs.length === 0) {
    return null;
  }
  const hunks: Hunk[] = [];
  let room = BOUND;
  for (const diff of diffs) {
    if (room <= 0) {
      break;
    }
    const produced = diffHunks(diff.oldText, diff.newText, room);
    for (const hunk of produced) {
      hunks.push(hunk);
      for (const line of hunk.lines) {
        room -= line.length + 1;
      }
    }
  }
  return hunks.length === 0 ? null : hunks;
}

/** The pictures `content` has, of the types a chat shows (inline images or image resources). */
export function picturesIn(content: readonly ToolCallContent[] | undefined): Picture[] {
  return (content ?? []).flatMap((entry) => {
    if (entry.type !== "content") {
      return [];
    }
    if (entry.content.type === "image") {
      const mime = imageMime(entry.content.mimeType);
      return mime === undefined ? [] : [{ mime, data: entry.content.data }];
    }
    if (entry.content.type === "resource" && entry.content.resource.blob !== undefined) {
      const mime = imageMime(entry.content.resource.mimeType ?? "");
      return mime === undefined ? [] : [{ mime, data: entry.content.resource.blob }];
    }
    return [];
  });
}

function extractOutput(
  content: readonly ToolCallContent[] | undefined,
  rawOutput: unknown,
): string | null {
  const parts: string[] = [];
  for (const entry of content ?? []) {
    if (entry.type === "content") {
      const piece = blockText(entry.content);
      if (piece !== "") {
        parts.push(piece);
      }
    }
  }
  if (parts.length > 0) {
    return tail(parts.join("\n"));
  }
  if (typeof rawOutput === "string" && rawOutput !== "") {
    return tail(rawOutput);
  }
  const fields = fieldsOf(rawOutput);
  const stdout = text(fields, "stdout") ?? text(fields, "output");
  const stderr = text(fields, "stderr");
  const nonEmpty = [stdout, stderr].filter(
    (part): part is string => part !== undefined && part !== "",
  );
  const joined = nonEmpty.join("\n");
  return joined === "" ? null : tail(joined);
}

function extractExitCode(rawOutput: unknown, status: string | null | undefined): number | null {
  const fields = fieldsOf(rawOutput);
  const code = fields["exitCode"] ?? fields["exit_code"];
  if (typeof code === "number" && Number.isInteger(code)) {
    return code;
  }
  return status === "completed" ? 0 : null;
}

function itemStatusOf(status: string | null | undefined): Item["status"] {
  switch (status ?? "") {
    case "pending": {
      return "pending";
    }
    case "in_progress": {
      return "running";
    }
    case "completed": {
      return "completed";
    }
    case "failed": {
      return "failed";
    }
    default: {
      return "running";
    }
  }
}

/** Converts ACP `plan` entries into a Koyo `todos` timeline item. */
export function mapPlan(entries: readonly PlanEntry[]): ItemBody {
  const todos: Todo[] = entries.map((entry) => ({
    text: entry.content,
    status: todoStatus(entry.status),
  }));
  return { kind: "todos", payload: { todos } };
}

function todoStatus(status: string): Todo["status"] {
  if (status === "completed") {
    return "completed";
  }
  return status === "in_progress" ? "in_progress" : "pending";
}

/** Formats a `PreparedPrompt` into ACP `session/prompt` content blocks. */
export function promptBlocks(prepared: PreparedPrompt): ContentBlock[] {
  const images: ContentBlock[] = prepared.images.map(({ mime, data }) => (
    { type: "image", mimeType: mime, data }));
  const audio: ContentBlock[] = prepared.audio.map(({ mime, data }) => (
    { type: "audio", mimeType: mime, data }));
  const resources: ContentBlock[] = prepared.resources.map(({ uri, mime, blob }) => (
    { type: "resource", resource: { uri, mimeType: mime, blob } }));
  const words: ContentBlock[] = prepared.text === "" ? [] : [{ type: "text", text: prepared.text }];
  return [...images, ...audio, ...resources, ...words];
}
