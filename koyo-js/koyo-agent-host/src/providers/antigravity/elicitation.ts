import {
  type ElicitationParser,
  type ElicitFieldPlan,
  elicitFieldPlan,
} from "../acp/elicitation";
import type { ElicitProperty } from "../acp/schema";

const ANTIGRAVITY_Q = /^q([1-9]\d*)$/u;
const ANTIGRAVITY_OTHER = /^q([1-9]\d*)_other$/u;

/**
 * Parses Antigravity `ask_question` elicitation schemas (`qN` paired with `qN_other`) in numeric
 * order, returning `null` for generic schemas so the standard ACP parser handles them.
 */
export const parseAntigravityElicitation: ElicitationParser = (
  props: Readonly<Record<string, ElicitProperty>>,
  fallbackMessage: string,
): ElicitFieldPlan[] | null => {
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
  return ordered.map(([index, { key, prop }]) =>
    elicitFieldPlan({
      id: key,
      prop,
      header: single ? "Question" : `Question ${String(index)}`,
      question: prop.title ?? prop.description ?? fallbackMessage,
      otherId: others.get(index) ?? null,
    }));
};
