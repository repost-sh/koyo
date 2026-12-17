import { describe, expect, test } from "bun:test";

import { answerElicitation, answerPermission } from "../../src/providers/acp/permissions";
import type { PermissionOption, ToolCallPayload } from "../../src/providers/acp/schema";
import { Sink } from "../support/provider";

const OPTIONS: PermissionOption[] = [
  { optionId: "once", name: "Allow once", kind: "allow_once" },
  {
    optionId: "always",
    name: "Always allow",
    kind: "allow_always",
    _meta: { "agy.security.warning": "Allows future commands in this workspace." },
  },
  { optionId: "deny", name: "Reject", kind: "reject_once" },
];

const SHELL_CALL: ToolCallPayload = {
  toolCallId: "tc-shell",
  title: "Run tests",
  kind: "execute",
  rawInput: { command: "bun test" },
};

const EDIT_CALL: ToolCallPayload = {
  toolCallId: "tc-edit",
  title: "Edit file",
  kind: "edit",
  content: [{ type: "diff", path: "src/a.ts", oldText: "old\n", newText: "new\n" }],
};

function agyWarning(option: PermissionOption): string | null {
  const warning = option._meta?.["agy.security.warning"];
  return typeof warning === "string" && warning !== "" ? warning : null;
}

describe("ACP permission policy", () => {
  test("auto-allows Koyo read-only MCP tools even in ask mode", async () => {
    for (const title of ["mcp__koyo__tab_list", "mcp__koyo_ebe301f1__device_list"]) {
      const sink = new Sink();
      const result = await answerPermission({
        sessionId: "s1",
        toolCall: { toolCallId: "tc-mcp", title, kind: "other" },
        options: OPTIONS,
      }, {
        mode: "ask",
        nativeAutoActive: false,
        sink,
        signal: new AbortController().signal,
        onDeclined: () => {},
        onCancel: () => {},
      });
      expect(result).toEqual({ outcome: { outcome: "selected", optionId: "once" } });
      expect(sink.asked).toHaveLength(0);
    }
  });

  test("runs any of Koyo's tools unasked in auto, and asks about one that changes in ask",
    async () => {
      const answered = async (mode: "auto" | "ask"): Promise<number> => {
        const sink = new Sink();
        const controller = new AbortController();
        const asking = answerPermission({
          sessionId: "s1",
          toolCall: { toolCallId: "tc-mcp", title: "mcp__koyo__terminal_open", kind: "other" },
          options: OPTIONS,
        }, {
          mode,
          nativeAutoActive: true,
          sink,
          signal: controller.signal,
          onDeclined: () => {},
          onCancel: () => {},
        });
        await Bun.sleep(0);
        controller.abort();
        await asking;
        return sink.asked.length;
      };
      expect(await answered("auto")).toBe(0);
      expect(await answered("ask")).toBe(1);
    });

  test("evaluates accept_edits, full_access and native auto modes live", async () => {
    const sink = new Sink();
    const edit = await answerPermission({
      sessionId: "s1",
      toolCall: EDIT_CALL,
      options: OPTIONS,
    }, {
      mode: "accept_edits",
      nativeAutoActive: false,
      sink,
      signal: new AbortController().signal,
      onDeclined: () => {},
      onCancel: () => {},
    });
    expect(edit).toEqual({ outcome: { outcome: "selected", optionId: "once" } });

    const full = await answerPermission({
      sessionId: "s1",
      toolCall: SHELL_CALL,
      options: OPTIONS,
    }, {
      mode: "full_access",
      nativeAutoActive: false,
      sink,
      signal: new AbortController().signal,
      onDeclined: () => {},
      onCancel: () => {},
    });
    expect(full).toEqual({ outcome: { outcome: "selected", optionId: "once" } });
    expect(sink.asked).toHaveLength(0);

    const nativeAuto = answerPermission({
      sessionId: "s1",
      toolCall: EDIT_CALL,
      options: OPTIONS,
    }, {
      mode: "auto",
      nativeAutoActive: true,
      sink,
      signal: new AbortController().signal,
      onDeclined: () => {},
      onCancel: () => {},
    });
    expect(sink.asked).toHaveLength(1);
    sink.asked[0]?.answer({ kind: "approval", decision: "allow", message: null });
    expect(await nativeAuto).toEqual({ outcome: { outcome: "selected", optionId: "once" } });
  });

  test("surfaces vendor optionWarning and translates allow_session, deny and cancel", async () => {
    const sink = new Sink();
    const declined: string[] = [];
    let cancelled = false;
    const pending = answerPermission({
      sessionId: "s1",
      toolCall: SHELL_CALL,
      options: OPTIONS,
    }, {
      mode: "ask",
      nativeAutoActive: false,
      sink,
      signal: new AbortController().signal,
      optionWarning: agyWarning,
      onDeclined: (id) => {
        declined.push(id);
      },
      onCancel: () => {
        cancelled = true;
      },
    });
    expect(sink.asked[0]?.payload).toMatchObject({
      kind: "approval",
      family: "command",
      detail: "bun test",
      reason: "Allows future commands in this workspace.",
      allowSession: { label: "Always allow" },
    });
    sink.asked[0]?.answer({ kind: "approval", decision: "allow_session", message: null });
    expect(await pending).toEqual({ outcome: { outcome: "selected", optionId: "always" } });

    const denying = answerPermission({
      sessionId: "s1",
      toolCall: SHELL_CALL,
      options: OPTIONS,
    }, {
      mode: "ask",
      nativeAutoActive: false,
      sink,
      signal: new AbortController().signal,
      onDeclined: (id) => {
        declined.push(id);
      },
      onCancel: () => {
        cancelled = true;
      },
    });
    sink.asked[1]?.answer({ kind: "approval", decision: "cancel", message: null });
    expect(await denying).toEqual({ outcome: { outcome: "cancelled" } });
    expect(declined).toEqual(["tc-shell"]);
    expect(cancelled).toBe(true);
  });

  test("routes vendor interaction_* to Question drawer even in full_access mode", async () => {
    const sink = new Sink();
    const asking = answerPermission({
      sessionId: "s1",
      toolCall: { toolCallId: "interaction_42", title: "Which target should I build?" },
      options: [
        { optionId: "opt_a", name: "Debug", kind: "allow_once" },
        { optionId: "opt_b", name: "Release", kind: "allow_once" },
      ],
    }, {
      mode: "full_access",
      nativeAutoActive: false,
      sink,
      signal: new AbortController().signal,
      isInteraction: (call) => call.toolCallId.startsWith("interaction_"),
      onDeclined: () => {},
      onCancel: () => {},
    });
    expect(sink.asked).toHaveLength(1);
    expect(sink.asked[0]?.payload).toMatchObject({
      kind: "question",
      live: true,
      questions: [{
        id: "interaction_42",
        question: "Which target should I build?",
        options: [
          { label: "Debug", description: null, preview: null },
          { label: "Release", description: null, preview: null },
        ],
      }],
    });
    sink.asked[0]?.answer({ kind: "question", answers: { interaction_42: ["Release"] } });
    expect(await asking).toEqual({ outcome: { outcome: "selected", optionId: "opt_b" } });
  });

  test("maps elicitation forms and declines empty responses", async () => {
    const sink = new Sink();
    const pending = answerElicitation({
      message: "Pick a region",
      requestedSchema: {
        type: "object",
        properties: {
          region: { type: "string", title: "Region", enum: ["us-central1", "europe-west4"] },
        },
      },
    }, sink, new AbortController().signal);
    sink.asked[0]?.answer({ kind: "question", answers: { region: ["europe-west4"] } });
    expect(await pending).toEqual({ action: "accept", content: { region: "europe-west4" } });

    const empty = answerElicitation({
      message: "Optional note",
      requestedSchema: { type: "object", properties: { note: { type: "string" } } },
    }, sink, new AbortController().signal);
    sink.asked[1]?.answer({ kind: "question", answers: { note: [] } });
    expect(await empty).toEqual({ action: "decline" });
  });

  test("folds Antigravity ask_question qN/qN_other pairs in numeric order with multi-select",
    async () => {
      const sink = new Sink();
      const pending = answerElicitation({
        message: "The agent has 3 questions.",
        requestedSchema: {
          type: "object",
          properties: {
            q1: {
              type: "string",
              title: "Which adapter should we use?",
              oneOf: [
                { const: "1", title: "ACP stdio", description: "Official transport" },
                { const: "2", title: "REST" },
              ],
            },
            q1_other: { type: "string", title: "Other" },
            q10: {
              type: "array",
              title: "Which checks should run?",
              items: {
                type: "string",
                anyOf: [
                  { const: "a", title: "Typecheck" },
                  { const: "b", title: "Lint" },
                ],
              },
            },
            q10_other: { type: "string", title: "Other" },
            q2: {
              type: "string",
              title: "Preferred rollout?",
              oneOf: [{ const: "fast", title: "Immediate" }],
            },
            q2_other: { type: "string", title: "Other" },
          },
        },
      }, sink, new AbortController().signal);

      expect(sink.asked).toHaveLength(1);
      const asked = sink.asked[0]?.payload;
      expect(asked?.kind).toBe("question");
      if (asked?.kind === "question") {
        expect(asked.questions.map((q) => [q.id, q.header, q.question, q.multiSelect])).toEqual([
          ["q1", "Question 1", "Which adapter should we use?", false],
          ["q2", "Question 2", "Preferred rollout?", false],
          ["q10", "Question 10", "Which checks should run?", true],
        ]);
        expect(asked.questions[0]?.options).toEqual([
          { label: "ACP stdio", description: "Official transport", preview: null },
          { label: "REST", description: null, preview: null },
        ]);
      }

      sink.asked[0]?.answer({
        kind: "question",
        answers: {
          q1: ["ACP stdio"],
          q2: ["Canary first"],
          q10: ["Typecheck", "Lint", "Custom benchmark"],
        },
      });
      expect(await pending).toEqual({
        action: "accept",
        content: {
          q1: "1",
          q2_other: "Canary first",
          q10: ["a", "b"],
          q10_other: "Custom benchmark",
        },
      });
    });
});
