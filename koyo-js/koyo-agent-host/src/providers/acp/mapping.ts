import type { Catalog, Command, Model } from "../../protocol/methods";
import type { Effort, Mode, Todo } from "../../protocol/model";
import type { ItemBody } from "../provider";
import type { PreparedPrompt } from "../shared/prompts";
import {
  type AvailableCommand,
  type ConfigOption,
  type ContentBlock,
  flattenConfigValues,
  type PlanEntry,
  type SessionModels,
} from "./schema";

export {
  blockText,
  commandOf,
  diffEntries,
  filePathOf,
  isKoyoMcpServer,
  type MappedTool,
  mapToolCall,
  mcpTarget,
  picturesIn,
  toolFamily,
  toolNameOf,
} from "./tools";

/** Raw ACP inputs used to construct a `Catalog`. */
export interface AcpCatalogInput {
  readonly configOptions?: readonly ConfigOption[] | undefined;
  readonly legacyModels?: SessionModels | undefined;
  readonly availableModes?: readonly string[] | undefined;
  readonly commands?: readonly AvailableCommand[] | undefined;
  readonly defaultMode?: Mode | null | undefined;
}

/** Finds the ACP `configOption` controlling the model, if advertised. */
export function findModelOption(options: readonly ConfigOption[]): ConfigOption | undefined {
  return options.find((opt) => opt.category === "model" || opt.id === "model");
}

/** Finds the ACP `configOption` controlling thinking/reasoning level, if advertised. */
export function findEffortOption(options: readonly ConfigOption[]): ConfigOption | undefined {
  return options.find((opt) => opt.category === "thought_level" || opt.id === "thought_level"
    || opt.id === "reasoning_effort");
}

/** Finds the ACP `configOption` toggling fast mode, if advertised. */
export function findFastOption(options: readonly ConfigOption[]): ConfigOption | undefined {
  return options.find((opt) => opt.id === "fast");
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
    case "minimal": { return "low"; }
    case "medium": { return "medium"; }
    case "high": { return "high"; }
    case "xhigh":
    case "very_high": { return "xhigh"; }
    case "max": { return "max"; }
    default: { return undefined; }
  }
}

/** Finds the ACP config value matching Koyo `effort` inside `option`. */
export function acpValueForEffort(effort: Effort, option: ConfigOption): string | undefined {
  const values = flattenConfigValues(option);
  return values.find((entry) => effortFromAcp(entry.value) === effort)?.value;
}

/** Builds Koyo's `Catalog` from ACP config options, legacy models and slash commands. */
export function catalogFromAcp(
  input: AcpCatalogInput,
  mapCatalog?: (catalog: Catalog, input: AcpCatalogInput) => Catalog,
): Catalog {
  const options = input.configOptions ?? [];
  const modelOpt = findModelOption(options);
  const effortOpt = findEffortOption(options);
  const efforts = effortsOf(effortOpt);
  const auto = input.availableModes?.includes("auto") === true;
  const models = modelsOf(modelOpt, input.legacyModels, efforts, auto);
  const defaultModel = modelOpt?.currentValue ?? input.legacyModels?.currentModelId ?? null;
  const catalog: Catalog = {
    models,
    commands: commandsOf(input.commands ?? []),
    defaultMode: input.defaultMode ?? null,
    defaultModel,
  };
  return mapCatalog === undefined ? catalog : mapCatalog(catalog, input);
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

function modelsOf(
  option: ConfigOption | undefined,
  legacy: SessionModels | undefined,
  efforts: readonly Effort[],
  auto: boolean,
): Model[] {
  const entries = option === undefined
    ? (legacy?.availableModels ?? []).map((entry) => ({ id: entry.modelId, name: entry.name }))
    : flattenConfigValues(option).map((entry) => ({ id: entry.value, name: entry.name }));
  return entries.map(({ id, name }) => ({
    id,
    name,
    label: name,
    runs: null,
    efforts: [...efforts],
    fast: false,
    auto,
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
