import type { Catalog, Model } from "../../protocol/methods";
import { Effort } from "../../protocol/model";
import { type AcpCatalogInput, effortFromAcp } from "../acp/mapping";
import type { SessionModels } from "../acp/schema";

const ORCHESTRATOR_PRESET = /^Orchestrator \((.+)\)$/u;

const FRIENDLY_MODELS: readonly (readonly [string, string])[] = [
  ["gemini-pro-orchestrator-neon", "Gemini Neon"],
  ["gemini-pro-orchestrator", "Gemini Carbon"],
  ["gemini-flash-worker-agy", "Gemini Flash"],
  ["gemini-helium", "Gemini Helium"],
  ["gemini-4-hydrogen", "Gemini Hydrogen"],
  ["gemini-4-neon", "Gemini Neon"],
  ["gemini-4-carbon", "Gemini Carbon"],
  ["claude-opus-5-5", "Claude Opus 5.5"],
  ["claude-sonnet-5-5", "Claude Sonnet 5.5"],
];

/** Converts raw `agy` model ids into concise display names. */
export function friendlyAntigravityModel(raw: string): string {
  const lower = raw.trim().toLowerCase();
  for (const [prefix, label] of FRIENDLY_MODELS) {
    if (lower === prefix || lower.startsWith(`${prefix}-`)) {
      return label;
    }
  }
  return raw.trim();
}

/** Whether `rawModel` identifies an Orchestrator planner model. */
export function isPlannerModel(rawModel: string): boolean {
  return rawModel.trim().toLowerCase().includes("orchestrator");
}

/**
 * Applies Antigravity-specific catalog normalization on top of the vendor-neutral ACP catalog:
 * rewrites `Orchestrator (Preset)` display names, infers per-model efforts from legacy
 * `availableModels`, and removes effort chips from Orchestrator presets.
 */
export function antigravityCatalog(catalog: Catalog, input: AcpCatalogInput): Catalog {
  const hasConfigOptions = (input.configOptions ?? []).length > 0;
  const models: Model[] = catalog.models.map((model) => {
    const display = displayModelName(model.name);
    let efforts = model.efforts;
    if (isPlannerModel(model.id)) {
      efforts = [];
    } else if (hasConfigOptions) {
      efforts = perModelEfforts(model.id, input.legacyModels, model.efforts);
    }
    return { ...model, name: display, label: display, efforts };
  });
  return { ...catalog, models };
}

function displayModelName(name: string): string {
  const match = ORCHESTRATOR_PRESET.exec(name);
  return match?.[1] === undefined ? name : `Orchestrator · ${match[1]}`;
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
