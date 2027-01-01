import { z } from "zod";

import type { Catalog, Command, Model } from "../../protocol/methods";
import { Effort } from "../../protocol/model";
import {
  type AcpCatalogInput,
  commandsOf,
  effortFromAcp,
  findFastOption,
} from "../acp/mapping";
import type { AcpRpc } from "../acp/rpc";
import { AvailableCommand, type SessionModels } from "../acp/schema";

const COMMANDS_TIMEOUT_MS = 5_000;

const GrokCommandsResult = z.object({
  commands: z.array(AvailableCommand).optional(),
}).loose();

const GrokEffortOption = z.object({
  id: z.string().optional(),
  value: z.string().optional(),
}).loose();

const GrokModelOption = z.object({
  id: z.string(),
}).loose();

const GrokModelMeta = z.object({
  reasoningEfforts: z.array(GrokEffortOption).optional(),
  modelOptions: z.array(GrokModelOption).optional(),
}).loose();
type GrokModelMeta = z.infer<typeof GrokModelMeta>;

/**
 * Applies Grok-specific catalog normalization on top of the vendor-neutral ACP catalog:
 * maps per-model `reasoningEfforts` from `models.availableModels[*]._meta` and detects
 * per-model `fast` support from `_meta.modelOptions` or a session `fast` config option.
 */
export function grokCatalog(catalog: Catalog, input: AcpCatalogInput): Catalog {
  const { byId, anyModelOptions } = parseModelMeta(input.legacyModels);
  const hasSessionFast = findFastOption(input.configOptions ?? []) !== undefined;
  const models: Model[] = catalog.models.map((model) => {
    const meta = byId.get(model.id);
    const fast = anyModelOptions
      ? (meta?.modelOptions?.some((option) => option.id === "fast") ?? false)
      : hasSessionFast;
    return {
      ...model,
      efforts: grokModelEfforts(meta, model.efforts),
      fast,
    };
  });
  return { ...catalog, models };
}

/** Queries Grok's `_x.ai/commands/list` extension for slash commands, skills, and workflows. */
export async function fetchGrokCommands(rpc: AcpRpc, sessionId: string): Promise<Command[]> {
  const result = await rpc.request(
    "_x.ai/commands/list",
    { sessionId },
    GrokCommandsResult,
    COMMANDS_TIMEOUT_MS,
  );
  return commandsOf(result.commands ?? []);
}

function parseModelMeta(legacy: SessionModels | undefined): {
  readonly byId: ReadonlyMap<string, GrokModelMeta>;
  readonly anyModelOptions: boolean;
} {
  const byId = new Map<string, GrokModelMeta>();
  let anyModelOptions = false;
  for (const entry of legacy?.availableModels ?? []) {
    const parsed = GrokModelMeta.safeParse(entry._meta);
    if (parsed.success) {
      byId.set(entry.modelId, parsed.data);
      if (parsed.data.modelOptions !== undefined) {
        anyModelOptions = true;
      }
    }
  }
  return { byId, anyModelOptions };
}

function grokModelEfforts(
  meta: GrokModelMeta | undefined,
  fallback: readonly Effort[],
): Effort[] {
  if (meta?.reasoningEfforts === undefined) {
    return [...fallback];
  }
  const found = new Set<Effort>();
  for (const entry of meta.reasoningEfforts) {
    const raw = entry.value ?? entry.id;
    const mapped = raw === undefined ? undefined : effortFromAcp(raw);
    if (mapped !== undefined) {
      found.add(mapped);
    }
  }
  return found.size === 0 ? [] : Effort.options.filter((level) => found.has(level));
}
