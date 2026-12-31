import type { Plan, PlanPhase, StepStatus, Time } from "../protocol/model";

/** One flat step reported by an agent that manages its own checklist (such as ACP `plan`). */
export interface ChecklistEntry {
  readonly content: string;
  readonly status: StepStatus;
}

/**
 * Projects flat checklist `entries` onto Koyo's persistent `Plan`, keeping prior step timestamps
 * when a step with the same title already existed.
 */
export function planFromEntries(
  prev: Plan | null,
  entries: readonly ChecklistEntry[],
  at: Time,
): Plan | null {
  if (entries.length === 0) {
    return null;
  }
  const prior = new Map<string, PlanPhase>();
  for (const phase of prev?.phases ?? []) {
    prior.set(phase.title, phase);
  }
  const phases: PlanPhase[] = entries.map((entry, index) => {
    const existing = prior.get(entry.content);
    const { startedAt, endedAt } = timesFor(existing, entry.status, at);
    return {
      id: String(index + 1),
      title: entry.content,
      detail: existing?.detail ?? null,
      status: entry.status,
      startedAt,
      endedAt,
      steps: [],
    };
  });
  const running = phases.find((phase) => phase.status === "running");
  const now = running?.title ?? null;
  const startedAt = prev?.startedAt ?? firstStart(phases);
  if (prev !== null && prev.now === now && prev.startedAt === startedAt
    && Bun.deepEquals(prev.phases, phases)) {
    return prev;
  }
  return { phases, now, startedAt, updatedAt: at };
}

function timesFor(
  existing: PlanPhase | undefined,
  status: StepStatus,
  at: Time,
): { readonly startedAt: Time | null; readonly endedAt: Time | null } {
  const prevStart = existing?.startedAt ?? null;
  const prevEnd = existing?.endedAt ?? null;
  if (existing?.status === status) {
    return { startedAt: prevStart, endedAt: prevEnd };
  }
  switch (status) {
    case "running": {
      return { startedAt: prevStart ?? at, endedAt: null };
    }
    case "blocked": {
      return { startedAt: prevStart, endedAt: null };
    }
    case "pending": {
      return { startedAt: null, endedAt: null };
    }
    case "done":
    case "skipped": {
      return { startedAt: prevStart, endedAt: prevEnd ?? at };
    }
  }
}

function firstStart(phases: readonly PlanPhase[]): Time | null {
  const starts = phases.flatMap((phase) => (phase.startedAt === null ? [] : [phase.startedAt]));
  return starts.toSorted().at(0) ?? null;
}
