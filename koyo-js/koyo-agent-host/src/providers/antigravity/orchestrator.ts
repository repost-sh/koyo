import { z } from "zod";

import { type ChecklistEntry, stepStatusOf } from "../../progress/entries";
import type { Orchestrator, OrchestratorPhase } from "../../protocol/swarm";
import { fieldsOf, text } from "../shared/bounds";
import { parsedJson } from "../shared/files";
import { friendlyAntigravityModel, isPlannerModel } from "./catalog";
import { TranscriptCursor, TranscriptToolCall } from "./transcript";

export const ORCHESTRATOR_PLAN_PATH = "orchestrator://plan";

const ParentTranscriptLine = z.object({
  step_index: z.number().int().nonnegative(),
  type: z.string().optional(),
  model: z.string().optional(),
  tool_calls: z.array(TranscriptToolCall).optional(),
});
type ParentTranscriptLine = z.infer<typeof ParentTranscriptLine>;

/** Callbacks receiving hydrated checklist steps, plans, and Orchestrator phase transitions. */
export interface OrchestratorCallbacks {
  readonly onPlan: (plan: string) => void;
  readonly onHydratedSteps: (steps: readonly ChecklistEntry[]) => void;
  readonly onState: (orchestrator: Orchestrator) => void;
}

/** Parses `update_steps` `rawInput.steps` into Koyo checklist entries. */
export function stepsFromRawInput(rawInput: unknown): ChecklistEntry[] {
  const rawSteps = fieldsOf(rawInput)["steps"];
  if (!Array.isArray(rawSteps)) {
    return [];
  }
  const entries: ChecklistEntry[] = [];
  for (const item of rawSteps) {
    const fields = fieldsOf(item);
    const title = text(fields, "title")?.trim();
    if (title === undefined || title === "") {
      continue;
    }
    entries.push({ content: title, status: stepStatusOf(text(fields, "status")) });
  }
  return entries;
}

/**
 * Incrementally tails the parent session's `transcript_full.jsonl` and combines it with live tool
 * hints to track Orchestrator planner/executor transitions, handoff counts, and persisted plans.
 */
export class OrchestratorTracker {
  readonly #callbacks: OrchestratorCallbacks;
  readonly #seenLiveHandoffs = new Set<string>();
  readonly #seenTranscriptHandoffs = new Set<number>();
  #cursor: { readonly brainDir: string; readonly reader: TranscriptCursor } | null = null;
  #hydrated = false;
  #active = false;
  #phase: OrchestratorPhase = "planning";
  #plannerModel: string | null = null;
  #executorModel: string | null = null;
  #activeModel: string | null = null;
  #handoffs = 0;
  #unmatchedLiveHandoffs = 0;
  #lastEmitted: Orchestrator | null = null;

  constructor(callbacks: OrchestratorCallbacks) {
    this.#callbacks = callbacks;
  }

  /** Records the session's selected model when known from ACP session config. */
  noteModel(model: string | null): void {
    if (model === null || !isPlannerModel(model)) {
      return;
    }
    this.#active = true;
    this.#plannerModel = friendlyAntigravityModel(model);
    if (this.#phase === "planning" || this.#activeModel === null) {
      this.#activeModel = this.#plannerModel;
    }
    this.#emit();
  }

  /** Records a live `exit_plan_mode` tool call before it lands in `transcript_full.jsonl`. */
  noteExitPlan(toolCallId: string, plan: string): void {
    if (this.#seenLiveHandoffs.has(toolCallId)) {
      return;
    }
    this.#seenLiveHandoffs.add(toolCallId);
    this.#active = true;
    this.#phase = "executing";
    this.#handoffs += 1;
    this.#unmatchedLiveHandoffs += 1;
    if (this.#executorModel !== null) {
      this.#activeModel = this.#executorModel;
    }
    this.#callbacks.onPlan(plan);
    this.#emit();
  }

  /** Records a live `enter_plan_mode` handback to the planner. */
  noteEnterPlan(): void {
    this.#enterPlan();
    this.#emit();
  }

  /** Reads any newly appended lines from the parent session's `transcript_full.jsonl`. */
  async poll(brainDir: string): Promise<void> {
    if (this.#cursor?.brainDir !== brainDir) {
      this.#cursor = { brainDir, reader: new TranscriptCursor(brainDir) };
    }
    const lines = await this.#cursor.reader.readLines();
    if (lines === null || lines.length === 0) {
      return;
    }
    let steps: ChecklistEntry[] = [];
    let plan: string | null = null;
    for (const raw of lines) {
      const found = this.#ingestLine(raw);
      if (found.steps.length > 0) {
        steps = found.steps;
      }
      if (found.plan !== null) {
        plan = found.plan;
      }
    }
    if (!this.#hydrated && steps.length > 0) {
      this.#callbacks.onHydratedSteps(steps);
    }
    if (plan !== null) {
      this.#callbacks.onPlan(plan);
    }
    this.#hydrated = true;
    this.#emit();
  }

  #enterPlan(): void {
    this.#active = true;
    this.#phase = "planning";
    if (this.#plannerModel !== null) {
      this.#activeModel = this.#plannerModel;
    }
  }

  #ingestLine(raw: string): { readonly steps: ChecklistEntry[]; readonly plan: string | null } {
    if (!raw.includes('"PLANNER_RESPONSE"')) {
      return { steps: [], plan: null };
    }
    const parsed = ParentTranscriptLine.safeParse(parsedJson(raw));
    return parsed.success && parsed.data.type === "PLANNER_RESPONSE"
      ? this.#ingestPlanner(parsed.data)
      : { steps: [], plan: null };
  }

  #ingestPlanner(
    entry: ParentTranscriptLine,
  ): { readonly steps: ChecklistEntry[]; readonly plan: string | null } {
    const calls = entry.tool_calls ?? [];
    const exitsPlan = calls.some((call) => call.name === "exit_plan_mode");
    if (entry.model !== undefined && entry.model.trim() !== "") {
      this.#recordModel(entry.model, exitsPlan);
    }
    let steps: ChecklistEntry[] = [];
    let plan: string | null = null;
    for (const call of calls) {
      if (call.name === "update_steps" && !this.#hydrated) {
        const parsed = stepsFromRawInput(call.args);
        if (parsed.length > 0) {
          steps = parsed;
        }
      } else if (call.name === "exit_plan_mode") {
        const body = text(fieldsOf(call.args), "plan")?.trim() ?? "";
        if (body !== "") {
          plan = body;
          this.#recordTranscriptHandoff(entry.step_index);
        }
      } else if (call.name === "enter_plan_mode") {
        this.#enterPlan();
      }
    }
    return { steps, plan };
  }

  #recordModel(rawModel: string, exitsPlan: boolean): void {
    const friendly = friendlyAntigravityModel(rawModel);
    if (isPlannerModel(rawModel)) {
      this.#active = true;
      this.#plannerModel = friendly;
      if (!exitsPlan) {
        this.#phase = "planning";
        this.#activeModel = friendly;
      }
      return;
    }
    if (this.#active && this.#handoffs > 0) {
      this.#phase = "executing";
      this.#executorModel = friendly;
      this.#activeModel = friendly;
    }
  }

  #recordTranscriptHandoff(stepIndex: number): void {
    if (this.#seenTranscriptHandoffs.has(stepIndex)) {
      return;
    }
    this.#seenTranscriptHandoffs.add(stepIndex);
    this.#active = true;
    this.#phase = "executing";
    if (this.#unmatchedLiveHandoffs > 0) {
      this.#unmatchedLiveHandoffs -= 1;
    } else {
      this.#handoffs += 1;
    }
  }

  #emit(): void {
    if (!this.#active) {
      return;
    }
    const next: Orchestrator = {
      phase: this.#phase,
      plannerModel: this.#plannerModel,
      executorModel: this.#executorModel,
      activeModel: this.#activeModel,
      handoffs: this.#handoffs,
      planPath: this.#handoffs > 0 ? ORCHESTRATOR_PLAN_PATH : null,
    };
    if (!Bun.deepEquals(next, this.#lastEmitted)) {
      this.#lastEmitted = next;
      this.#callbacks.onState(next);
    }
  }
}
