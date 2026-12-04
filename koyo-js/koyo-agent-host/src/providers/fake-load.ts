/**
 * What the fake does for the perf scenes (`.agents/skills/verify/bin/perf-scenes`): an answer
 * streamed a token at a time at a set rate, as a model streams one, and a thread filled with
 * many items at once, as a long session leaves one.
 *
 * - `Stream <rate> tokens a second for <seconds> seconds`: one `item.appended` a token.
 * - `Make <count> items`: that many answers of a paragraph each, every one completed.
 */
import type { ItemBody } from "./provider";

/** The few methods of a fake session these use. */
export interface LoadSession {
  report: (event: LoadEvent) => void;
  startsText: (key: string) => void;
  finished: () => void;
}

type LoadEvent =
  | { readonly type: "item.started"; readonly key: string; readonly item: ItemBody }
  | { readonly type: "item.appended"; readonly key: string; readonly text: string }
  | {
    readonly type: "item.updated";
    readonly key: string;
    readonly item: ItemBody;
    readonly status: "completed";
  };

/** What a turn's text asks of the fake's load, if anything. */
export type Load =
  | { readonly kind: "stream"; readonly rate: number; readonly seconds: number }
  | { readonly kind: "fill"; readonly count: number };

const STREAM = /^Stream (\d+) tokens a second for (\d+) seconds/;
const FILL = /^Make (\d+) items/;

/** The most a turn may ask for, so a typo can't hang the host. */
const MOST_TOKENS = 1_000_000;
const MOST_ITEMS = 100_000;

/** How often the stream reports the tokens that came due. */
const TICK_MS = 5;

/** The load `text` asks for, or `undefined` for an ordinary turn. */
export function loadOf(text: string): Load | undefined {
  const streamed = STREAM.exec(text);
  if (streamed !== null) {
    const rate = Number(streamed[1]);
    const seconds = Number(streamed[2]);
    const fits = rate > 0 && seconds > 0 && rate * seconds <= MOST_TOKENS;
    return fits ? { kind: "stream", rate, seconds } : undefined;
  }
  const filled = FILL.exec(text);
  if (filled !== null) {
    const count = Number(filled[1]);
    if (count > 0 && count <= MOST_ITEMS) {
      return { kind: "fill", count };
    }
  }
  return undefined;
}

/** The text of token `index`: a word, a space after it, and a line break now and then. */
function token(index: number): string {
  return index % 40 === 39 ? `word${String(index)}\n\n` : `word${String(index)} `;
}

/** Does `load` in `session`, the turn being its `count`th, and ends the turn once it's done. */
export function carry(session: LoadSession, load: Load, count: number): void {
  switch (load.kind) {
    case "stream":
      stream(session, load, count);
      break;
    case "fill":
      fill(session, load.count, count);
      session.finished();
      break;
  }
}

interface Rate {
  readonly rate: number;
  readonly seconds: number;
}

function stream(session: LoadSession, load: Rate, count: number): void {
  const key = `stream-${String(count)}`;
  const total = load.rate * load.seconds;
  const began = performance.now();
  let sent = 0;
  let text = "";
  session.startsText(key);
  const timer = setInterval(() => {
    const due = Math.min(total, Math.floor(((performance.now() - began) / 1000) * load.rate));
    for (; sent < due; sent += 1) {
      const piece = token(sent);
      text += piece;
      session.report({ type: "item.appended", key, text: piece });
    }
    if (sent >= total) {
      clearInterval(timer);
      const item: ItemBody = { kind: "assistant_text", payload: { text } };
      session.report({ type: "item.updated", key, item, status: "completed" });
      session.finished();
    }
  }, TICK_MS);
}

function fill(session: LoadSession, items: number, count: number): void {
  for (let index = 0; index < items; index += 1) {
    const key = `fill-${String(count)}-${String(index)}`;
    const sentence = "a sentence of an answer, long enough to wrap. ";
    const text = `Item ${String(index)}: ${sentence.repeat(4)}`;
    const item: ItemBody = { kind: "assistant_text", payload: { text } };
    session.report({ type: "item.started", key, item });
    session.report({ type: "item.updated", key, item, status: "completed" });
  }
}
