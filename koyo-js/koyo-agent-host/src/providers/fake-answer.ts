import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { log } from "../log";
import { PROGRESS_SERVER, PROGRESS_TOOL } from "../progress/prompt";
import { planLabel } from "../progress/tool";
import type { FakeSession } from "./fake";
import { carry, loadOf } from "./fake-load";
import { MARKDOWN, SHOW_MARKDOWN, THINKING_MS, THOUGHT } from "./fake-markdown";
import { DRAW_PICTURE, PICTURES, SHOW_PICTURES } from "./fake-pictures";
import type { ItemBody, TurnInput } from "./provider";

/**
 * What a turn starts with for the fake to show the entry its chat's agent would start Koyo's MCP
 * server with: what its place runs for it, as the agent there would run it.
 */
export const KOYO_TOOLS_TURN = "Show Koyo's tools";
/** What the fake answers `KOYO_TOOLS_TURN` with while its chat has no Koyo tools. */
export const KOYO_TOOLS_OFF = "Koyo's tools are off in this chat.";

/** What a turn starts with for the fake to do some work before it answers. */
const SHOW_WORK = "Show your work";
/** What a turn starts with for the fake to leave a task running in the background. */
const IN_BACKGROUND = "Keep working in the background";
/**
 * What a turn starts with for the fake to think until it's asked to stop, and only then end,
 * interrupted: a turn at work for as long as a stop takes to come.
 */
export const UNTIL_STOPPED = "Work until stopped";
/** What the fake thinks while it works until it's stopped. */
const STOPPED_THOUGHT = "Working on it until I'm asked to stop.";
type ToolPayload = Extract<ItemBody, { kind: "tool" }>["payload"];

/** What a turn starts with for the fake to keep a plan, moving it along until it's all done. */
const SHOW_PLAN = "Show your plan";
/** What a turn starts with for the fake to keep a plan and end the turn with a step running. */
const PAUSE_PLAN = "Show your plan, then stop";
/** How many of `SHOWN_PLAN`'s calls a turn that stops partway makes. */
const PAUSED_AFTER = 3;
/** How long the fake's plan waits between its updates. */
const PLAN_STEP_MS = 800;

/** The calls of the progress tool a turn that asks for a plan makes, in order. */
export const SHOWN_PLAN: readonly unknown[] = [
  {
    steps: [
      {
        id: "1",
        title: "Reproduce the flaky ledger test",
        detail: "Run the ledger suite until it fails and keep the seed that breaks it.",
        status: "running",
      },
      { id: "1.1", parent: "1", title: "Run the ledger suite until it fails", status: "running" },
      { id: "1.2", parent: "1", title: "Keep the seed that breaks it" },
      {
        id: "2",
        title: "Fix the rounding race in settle()",
        detail: "Settle under one lock so a concurrent post can't round twice.",
      },
      { id: "2.1", parent: "2", title: "Hold the ledger lock across settle" },
      {
        id: "2.2",
        parent: "2",
        title: "Run the suite 200 times with the seed",
        detail: "Any failure reopens 2.1.",
      },
      {
        id: "3",
        title: "Note the cause in the ledger changelog",
        detail: "One line under Fixed, done once it's in the diff.",
      },
    ],
    now: "running the ledger suite",
  },
  { steps: [{ id: "1.1", status: "done" }, { id: "1.2", status: "running" }] },
  {
    steps: [{ id: "1.2", status: "done" }, { id: "2.1", status: "running" }],
    now: "taking the ledger lock in settle()",
  },
  {
    steps: [{ id: "2.1", status: "done" }, { id: "2.2", status: "running" }],
    now: "running the suite with seed 7731",
  },
  {
    steps: [{ id: "2.2", status: "done" }, { id: "3", status: "running" }],
    now: "writing the changelog line",
  },
  { steps: [{ id: "3", status: "done" }], now: "" },
];

/** Calls the progress tool with each of `calls`, a while apart, each a row of the turn. */
async function showPlan(
  session: FakeSession,
  turn: number,
  calls: readonly unknown[],
): Promise<void> {
  const base = {
    output: null, exitCode: null, patch: null, files: [], server: PROGRESS_SERVER, images: [],
  };
  for (const [index, input] of calls.entries()) {
    if (index > 0) {
      await Bun.sleep(PLAN_STEP_MS);
    }
    const key = `plan-${String(turn)}-${String(index)}`;
    const payload: ToolPayload = {
      ...base, name: PROGRESS_TOOL, family: "mcp", label: planLabel(input), input: null,
    };
    session.report({ type: "item.started", key, item: { kind: "tool", payload } });
    const got = await session.plan(input);
    const item: ItemBody = { kind: "tool", payload: { ...payload, output: got.text } };
    const status = got.refused ? "failed" : "completed";
    session.report({ type: "item.updated", key, item, status });
  }
}

/** The work a turn that asks for it does: it thinks, reads, edits, tests, writes and plans. */
function work(session: FakeSession, turn: number): void {
  const done = (key: string, item: ItemBody, started: ItemBody = item): void => {
    const id = `${key}-${String(turn)}`;
    session.report({ type: "item.started", key: id, item: started });
    session.report({ type: "item.updated", key: id, item, status: "completed" });
  };
  const tool = (key: string, payload: ToolPayload): void => {
    const started = { ...payload, output: null, exitCode: null, patch: null };
    done(key, { kind: "tool", payload }, { kind: "tool", payload: started });
  };
  const base = {
    input: {}, output: null, exitCode: null, patch: null, files: [], server: null, images: [],
  };
  done("thought", {
    kind: "reasoning",
    payload: { text: "The last line goes missing when a file doesn't end in a newline." },
  });
  tool("read", {
    ...base, name: "Read", family: "read", label: "src/lines.rs", files: ["src/lines.rs"],
    output: [
      "1\tpub fn lines(text: &str) -> Vec<&str> {",
      "2\t    text.split_terminator('\\n').collect()",
      "3\t}",
    ].join("\n"),
  });
  tool("search", {
    ...base, name: "Grep", family: "search", label: "split_terminator",
    output: "src/lines.rs:2\nsrc/main.rs:12",
  });
  tool("edit", {
    ...base, name: "Edit", family: "edit", label: "src/lines.rs", files: ["src/lines.rs"],
    patch: [
      {
        oldStart: 1, oldLines: 4, newStart: 1, newLines: 5, lines: [
          " /// The lines of `text`, the last one kept whether or not a newline ends it.",
          " pub fn lines(text: &str) -> Vec<&str> {",
          "-    text.split_terminator('\\n').collect()",
          "+    let trimmed = text.strip_suffix('\\n').unwrap_or(text);",
          "+    trimmed.split('\\n').collect()",
          " }",
        ],
      },
      {
        oldStart: 40, oldLines: 3, newStart: 41, newLines: 3, lines: [
          " #[cfg(test)]",
          "-mod test {",
          "+mod tests {",
          "     use super::*;",
        ],
      },
    ],
  });
  const printed = [
    "   Compiling lines v0.1.0 (/work/lines)",
    "    Finished `test` profile [unoptimized + debuginfo] target(s) in 1.42s",
    "     Running unittests src/lib.rs (target/debug/deps/lines-3f2a)",
    "",
    "running 4 tests",
    "test tests::empty_text_has_no_lines: ok",
    "test tests::a_trailing_newline_starts_no_line: ok",
    "test tests::the_last_line_is_kept: ok",
    "test tests::windows_endings_stay: ok",
    "",
    "test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out",
  ];
  tool("command", {
    ...base, name: "Bash", family: "command", label: "cargo test", exitCode: 0,
    output: printed.join("\n"),
  });
  tool("write", {
    ...base, name: "Write", family: "edit", label: "tests/lines.rs", files: ["tests/lines.rs"],
    patch: [{
      oldStart: 0, oldLines: 0, newStart: 1, newLines: 6, lines: [
        "+use lines::lines;",
        "+",
        "+#[test]",
        "+fn the_last_line_is_kept() {",
        "+    assert_eq!(lines(\"a\\nb\"), [\"a\", \"b\"]);",
        "+}",
      ],
    }],
  });
  done("todos", {
    kind: "todos",
    payload: {
      todos: [
        { text: "Keep the last line", status: "completed" },
        { text: "Test it", status: "completed" },
        { text: "Say what changed", status: "in_progress" },
      ],
    },
  });
}

/** Draws the first of the fake's pictures in a file of a folder of its own, and what shows it. */
function drawn(): string {
  const [first] = PICTURES;
  const path = join(mkdtempSync(join(tmpdir(), "koyo-fake-")), first?.file ?? "picture.png");
  writeFileSync(path, Buffer.from(first?.picture.data ?? "", "base64"));
  const shown = `![A ledger, before](${path})`;
  return `Here's your picture.\n\n${shown}\n\n- [The file](${path}) is ready to use.`;
}

/** Reads each of the fake's pictures, a file each, whose tool gives it back. */
function givePictures(session: FakeSession, turn: number): void {
  for (const { file, picture } of PICTURES) {
    const key = `picture-${file}-${String(turn)}`;
    const item: ItemBody = {
      kind: "tool",
      payload: {
        name: "Read", family: "read", label: file, input: {}, output: null, exitCode: null,
        patch: null, files: [file], server: null, images: [],
      },
    };
    session.report({ type: "item.started", key, item });
    session.report({
      type: "item.updated", key, item, status: "completed", pictures: [picture],
    });
  }
}

/**
 * Answers `turn` with its text said back, streamed in two pieces: at once, or once the plan a
 * turn that asks for one keeps is all done, or has gone a few steps for one that stops partway.
 */
export function answer(session: FakeSession, turn: TurnInput): void {
  const count = session.turns.length;
  session.started();
  const load = loadOf(turn.text);
  if (load !== undefined) {
    carry(session, load, count);
    return;
  }
  if (turn.text.startsWith(KOYO_TOOLS_TURN)) {
    told(session, count, koyoToolsShown(session));
    return;
  }
  if (turn.text.startsWith(SHOW_PLAN)) {
    const paused = turn.text.startsWith(PAUSE_PLAN);
    const calls = paused ? SHOWN_PLAN.slice(0, PAUSED_AFTER) : SHOWN_PLAN;
    showPlan(session, count, calls).then(() => {
      saidBack(session, turn, count);
    }, (error: unknown) => {
      log.warn("The fake's plan stopped", error);
    });
    return;
  }
  if (turn.text.startsWith(SHOW_MARKDOWN)) {
    shownMarkdown(session, count).then(() => {}, (error: unknown) => {
      log.warn("The fake's markdown stopped", error);
    });
    return;
  }
  if (turn.text.startsWith(UNTIL_STOPPED)) {
    workedUntilStopped(session, count).then(() => {}, (error: unknown) => {
      log.warn("The fake's work until stopped failed", error);
    });
    return;
  }
  if (turn.text.startsWith(SHOW_WORK)) {
    work(session, count);
  }
  if (turn.text.startsWith(DRAW_PICTURE)) {
    told(session, count, drawn());
    return;
  }
  if (turn.text.startsWith(SHOW_PICTURES)) {
    givePictures(session, count);
  }
  if (turn.text.startsWith(IN_BACKGROUND)) {
    session.report({ type: "background", tasks: 1 });
  }
  saidBack(session, turn, count);
}

/**
 * What starts Koyo's MCP server for `session`'s chat, as its place runs the entry its spec has,
 * with the environment that names the chat: the program, its words, and the folder and the
 * environment it runs with where the place gives them, as JSON. Run as it is, it starts the
 * server where the chat's agent would. `KOYO_TOOLS_OFF` while the chat has no entry, or the fake
 * no places.
 */
function koyoToolsShown(session: FakeSession): string {
  const { spec, places } = session;
  const entry = spec.koyoTools;
  if (entry === null || places === undefined) {
    return KOYO_TOOLS_OFF;
  }
  const { command, args, cwd, env } = places.of(spec.cwd).process({
    command: entry.command,
    args: [...entry.args],
    cwd: spec.cwd,
    env: { KOYO_CHAT: spec.threadId },
  });
  return JSON.stringify({ command, args, cwd, env });
}

/** Thinks for a few seconds, does the work, then answers in markdown and ends the turn. */
async function shownMarkdown(session: FakeSession, turn: number): Promise<void> {
  const key = `thinking-${String(turn)}`;
  const thought: ItemBody = { kind: "reasoning", payload: { text: THOUGHT } };
  session.report({ type: "item.started", key, item: thought });
  await Bun.sleep(THINKING_MS);
  session.report({ type: "item.updated", key, item: thought, status: "completed" });
  work(session, turn);
  told(session, turn, MARKDOWN);
}

/**
 * Thinks until the session is asked to stop the turn, then ends it interrupted, as a driver
 * reports a turn its agent stopped: what was open left for the turn's end to close.
 */
async function workedUntilStopped(session: FakeSession, turn: number): Promise<void> {
  const key = `thinking-${String(turn)}`;
  const thought: ItemBody = { kind: "reasoning", payload: { text: STOPPED_THOUGHT } };
  session.report({ type: "item.started", key, item: thought });
  await session.stopped();
  session.finished("interrupted");
}

/** Answers with `text`, whole, as the turn's one completed answer, and ends the turn. */
function told(session: FakeSession, count: number, text: string): void {
  const key = `answer-${String(count)}`;
  session.startsText(key);
  session.report({ type: "item.appended", key, text });
  const item: ItemBody = { kind: "assistant_text", payload: { text } };
  session.report({ type: "item.updated", key, item, status: "completed" });
  session.finished();
}

/** Says `turn`'s text back, streamed in two pieces, and ends the turn. */
function saidBack(session: FakeSession, turn: TurnInput, count: number): void {
  const key = `answer-${String(count)}`;
  const opening = "You said: ";
  session.startsText(key);
  session.report({ type: "item.appended", key, text: opening });
  session.report({ type: "item.appended", key, text: turn.text });
  const item: ItemBody = { kind: "assistant_text", payload: { text: `${opening}${turn.text}` } };
  session.report({ type: "item.updated", key, item, status: "completed" });
  session.finished();
}
