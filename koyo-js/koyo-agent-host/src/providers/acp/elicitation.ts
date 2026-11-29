import type { Question, Response } from "../../protocol/model";
import type { SessionSink } from "../provider";
import type { ElicitChoice, ElicitParams, ElicitProperty } from "./schema";

type QuestionOption = Question["options"][number];

export type ElicitationResult =
  | { readonly action: "accept"; readonly content: Record<string, string | string[]> }
  | { readonly action: "decline" | "cancel" };

interface OptionEntry {
  readonly value: string;
  readonly label: string;
  readonly description: string | null;
}

interface FieldPlan {
  readonly id: string;
  readonly otherId: string | null;
  readonly multiSelect: boolean;
  readonly options: readonly OptionEntry[];
  readonly question: Question;
}

const ANTIGRAVITY_Q = /^q([1-9]\d*)$/u;
const ANTIGRAVITY_OTHER = /^q([1-9]\d*)_other$/u;

/** Presents an ACP `elicitation/create` form through Koyo's Question drawer and encodes answers. */
export async function answerElicitation(
  params: ElicitParams,
  sink: SessionSink,
  signal: AbortSignal,
): Promise<ElicitationResult> {
  const plans = buildFieldPlans(params);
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

function buildFieldPlans(params: ElicitParams): FieldPlan[] {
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
  const antigravity = parseAntigravityForm(props, params.message);
  return antigravity ?? parseGenericForm(props, params.message);
}

function parseAntigravityForm(
  props: Readonly<Record<string, ElicitProperty>>,
  fallbackMessage: string,
): FieldPlan[] | null {
  const questions = new Map<number, { readonly key: string; readonly prop: ElicitProperty }>();
  const others = new Map<number, string>();
  for (const [key, prop] of Object.entries(props)) {
    const qMatch = ANTIGRAVITY_Q.exec(key);
    if (qMatch?.[1] !== undefined) {
      questions.set(Number.parseInt(qMatch[1], 10), { key, prop });
      continue;
    }
    const otherMatch = ANTIGRAVITY_OTHER.exec(key);
    if (otherMatch?.[1] !== undefined) {
      others.set(Number.parseInt(otherMatch[1], 10), key);
      continue;
    }
    return null;
  }
  if (questions.size === 0 || others.size === 0) {
    return null;
  }
  for (const index of others.keys()) {
    if (!questions.has(index)) {
      return null;
    }
  }
  const ordered = [...questions.entries()].toSorted(([a], [b]) => a - b);
  const single = ordered.length === 1;
  return ordered.map(([index, { key, prop }]) => {
    const multiSelect = prop.type === "array";
    const options = optionsOf(prop, multiSelect);
    return {
      id: key,
      otherId: others.get(index) ?? null,
      multiSelect,
      options,
      question: {
        id: key,
        header: single ? "Question" : `Question ${String(index)}`,
        question: prop.title ?? prop.description ?? fallbackMessage,
        multiSelect,
        options: options.map(toQuestionOption),
      },
    };
  });
}

function parseGenericForm(
  props: Readonly<Record<string, ElicitProperty>>,
  fallbackMessage: string,
): FieldPlan[] {
  return Object.entries(props).map(([key, prop]) => {
    const multiSelect = prop.type === "array";
    const options = optionsOf(prop, multiSelect);
    return {
      id: key,
      otherId: null,
      multiSelect,
      options,
      question: {
        id: key,
        header: prop.title ?? key,
        question: prop.description ?? fallbackMessage,
        multiSelect,
        options: options.map(toQuestionOption),
      },
    };
  });
}

function optionsOf(prop: ElicitProperty, multiSelect: boolean): OptionEntry[] {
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

function toQuestionOption(entry: OptionEntry): QuestionOption {
  return { label: entry.label, description: entry.description, preview: null };
}

function encodeAnswers(
  plans: readonly FieldPlan[],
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
  options: readonly OptionEntry[],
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
  plan: FieldPlan,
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
