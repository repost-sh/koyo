import type { Question, Response } from "../../protocol/model";
import type { SessionSink } from "../provider";
import type { ElicitChoice, ElicitParams, ElicitProperty } from "./schema";

type QuestionOption = Question["options"][number];

export type ElicitationResult =
  | { readonly action: "accept"; readonly content: Record<string, string | string[]> }
  | { readonly action: "decline" | "cancel" };

interface ElicitOptionEntry {
  readonly value: string;
  readonly label: string;
  readonly description: string | null;
}

/** Parsed field mapping one elicitation schema entry to a Koyo Question drawer item. */
export interface ElicitFieldPlan {
  readonly id: string;
  readonly otherId: string | null;
  readonly multiSelect: boolean;
  readonly options: readonly ElicitOptionEntry[];
  readonly question: Question;
}

/** Specification for constructing one `ElicitFieldPlan`. */
export interface ElicitFieldSpec {
  readonly id: string;
  readonly prop: ElicitProperty;
  readonly header: string;
  readonly question: string;
  readonly otherId?: string | null;
}

/** Builds a normalized `ElicitFieldPlan` from one schema property and display metadata. */
export function elicitFieldPlan(spec: ElicitFieldSpec): ElicitFieldPlan {
  const multiSelect = spec.prop.type === "array";
  const options = elicitOptionsOf(spec.prop, multiSelect);
  return {
    id: spec.id,
    otherId: spec.otherId ?? null,
    multiSelect,
    options,
    question: {
      id: spec.id,
      header: spec.header,
      question: spec.question,
      multiSelect,
      options: options.map(toQuestionOption),
    },
  };
}

/** Optional provider-specific parser for non-standard ACP elicitation schemas. */
export type ElicitationParser = (
  props: Readonly<Record<string, ElicitProperty>>,
  fallbackMessage: string,
) => ElicitFieldPlan[] | null;

/** Presents an ACP `elicitation/create` form through Koyo's Question drawer and encodes answers. */
export async function answerElicitation(
  params: ElicitParams,
  sink: SessionSink,
  signal: AbortSignal,
  parseForm?: ElicitationParser,
): Promise<ElicitationResult> {
  const plans = buildFieldPlans(params, parseForm);
  const questions = plans.map((plan) => plan.question);
  const response = await askSafe(sink, questions, signal);
  if (response?.kind !== "question") {
    return { action: "cancel" };
  }
  const content = encodeAnswers(plans, response.answers);
  return Object.keys(content).length === 0 ? { action: "decline" } : { action: "accept", content };
}

async function askSafe(
  sink: SessionSink,
  questions: Question[],
  signal: AbortSignal,
): Promise<Response | null> {
  try {
    return await sink.ask({ kind: "question", questions, live: true }, signal, false);
  } catch {
    return null;
  }
}

function buildFieldPlans(
  params: ElicitParams,
  parseForm?: ElicitationParser,
): ElicitFieldPlan[] {
  const props = params.requestedSchema?.properties;
  if (props === undefined || Object.keys(props).length === 0) {
    return [{
      id: "response",
      otherId: null,
      multiSelect: false,
      options: [],
      question: {
        id: "response",
        header: "Input",
        question: params.message,
        multiSelect: false,
        options: [],
      },
    }];
  }
  return parseForm?.(props, params.message) ?? parseGenericForm(props, params.message);
}

function parseGenericForm(
  props: Readonly<Record<string, ElicitProperty>>,
  fallbackMessage: string,
): ElicitFieldPlan[] {
  return Object.entries(props).map(([key, prop]) =>
    elicitFieldPlan({
      id: key,
      prop,
      header: prop.title ?? key,
      question: prop.description ?? fallbackMessage,
    }));
}

function elicitOptionsOf(prop: ElicitProperty, multiSelect: boolean): ElicitOptionEntry[] {
  const choices: readonly ElicitChoice[] | undefined = multiSelect
    ? (prop.items?.anyOf ?? prop.items?.oneOf)
    : prop.oneOf;
  if (choices !== undefined && choices.length > 0) {
    return choices.map((choice) => ({
      value: choice.const,
      label: choice.title ?? choice.const,
      description: choice.description ?? null,
    }));
  }
  const values = multiSelect ? (prop.items?.enum ?? prop.enum) : prop.enum;
  return (values ?? []).map((value) => ({ value, label: value, description: null }));
}

function toQuestionOption(entry: ElicitOptionEntry): QuestionOption {
  return { label: entry.label, description: entry.description, preview: null };
}

function encodeAnswers(
  plans: readonly ElicitFieldPlan[],
  answers: Readonly<Record<string, readonly string[]>>,
): Record<string, string | string[]> {
  const content: Record<string, string | string[]> = {};
  for (const plan of plans) {
    const raw = answers[plan.id] ?? [];
    const picked = raw.map((text) => text.trim()).filter((text) => text !== "");
    if (picked.length === 0) {
      continue;
    }
    const { matched, custom } = splitSelected(plan.options, picked);
    for (const [key, value] of encodeFieldEntries(plan, matched, custom)) {
      content[key] = value;
    }
  }
  return content;
}

function splitSelected(
  options: readonly ElicitOptionEntry[],
  picked: readonly string[],
): { readonly matched: string[]; readonly custom: string[] } {
  const matched: string[] = [];
  const custom: string[] = [];
  for (const answer of picked) {
    const found = options.find((opt) => opt.label === answer || opt.value === answer);
    if (found === undefined) {
      custom.push(answer);
    } else {
      matched.push(found.value);
    }
  }
  return { matched, custom };
}

function encodeFieldEntries(
  plan: ElicitFieldPlan,
  matched: readonly string[],
  custom: readonly string[],
): [string, string | string[]][] {
  const entries: [string, string | string[]][] = [];
  if (plan.multiSelect) {
    if (matched.length > 0) {
      entries.push([plan.id, [...matched]]);
    } else if (plan.otherId === null && custom.length > 0) {
      entries.push([plan.id, [...custom]]);
    }
    if (plan.otherId !== null && custom.length > 0) {
      entries.push([plan.otherId, custom.join(", ")]);
    }
    return entries;
  }
  if (matched[0] !== undefined) {
    entries.push([plan.id, matched[0]]);
  }
  if (custom.length > 0) {
    const target = plan.otherId ?? plan.id;
    if (!entries.some(([key]) => key === target)) {
      entries.push([target, custom.join(", ")]);
    }
  }
  return entries;
}
