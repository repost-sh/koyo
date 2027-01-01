import { describe, expect, test } from "bun:test";

import { type AcpCatalogInput, catalogFromAcp, mapToolCall } from "../../src/providers/acp/mapping";
import { answerElicitation, answerPermission } from "../../src/providers/acp/permissions";
import type { PermissionOption, ToolCallPayload } from "../../src/providers/acp/schema";
import { antigravityCatalog } from "../../src/providers/antigravity/catalog";
import { parseAntigravityElicitation } from "../../src/providers/antigravity/elicitation";
import {
  antigravityKoyoTool,
  antigravityTranscriptTool,
  mapAntigravityTool,
} from "../../src/providers/antigravity/tools";
import type { ToolBody } from "../../src/providers/shared/bounds";
import { Sink } from "../support/provider";

const OPTIONS: PermissionOption[] = [
  { optionId: "once", name: "Allow once", kind: "allow_once" },
  { optionId: "deny", name: "Reject", kind: "reject_once" },
];

describe("Antigravity catalog normalization", () => {
  test("renames Orchestrator presets, infers per-model efforts and clears planner efforts",
    () => {
      const input: AcpCatalogInput = {
        configOptions: [
          {
            id: "model",
            category: "model",
            currentValue: "gemini-4-neon",
            options: [
              { value: "gemini-4-neon", name: "Gemini Neon" },
              { value: "gemini-4-carbon", name: "Gemini Carbon" },
              { value: "gemini-pro-orchestrator-neon", name: "Orchestrator (Neon)" },
              { value: "gemini-pro-orchestrator", name: "Orchestrator (Carbon)" },
            ],
          },
          {
            id: "thought_level",
            category: "thought_level",
            currentValue: "high",
            options: [
              { value: "low", name: "Low" },
              { value: "medium", name: "Medium" },
              { value: "high", name: "High" },
              { value: "xhigh", name: "Extra" },
            ],
          },
        ],
        legacyModels: {
          currentModelId: "gemini-4-neon-high",
          availableModels: [
            { modelId: "gemini-4-neon-high", name: "Gemini Neon (High)" },
            { modelId: "gemini-4-neon-xhigh", name: "Gemini Neon (XHigh)" },
            { modelId: "gemini-4-neon-low", name: "Gemini Neon (Low)" },
            { modelId: "gemini-4-carbon-high", name: "Gemini Carbon (High)" },
            { modelId: "gemini-4-carbon-medium", name: "Gemini Carbon (Medium)" },
            { modelId: "gemini-pro-orchestrator-neon", name: "Orchestrator (Neon)" },
            { modelId: "gemini-pro-orchestrator", name: "Orchestrator (Carbon)" },
          ],
        },
      };
      const catalog = antigravityCatalog(catalogFromAcp(input), input);
      expect(catalog.models.map((m) => ({ id: m.id, name: m.name, efforts: m.efforts }))).toEqual([
        { id: "gemini-4-neon", name: "Gemini Neon", efforts: ["low", "high", "xhigh"] },
        { id: "gemini-4-carbon", name: "Gemini Carbon", efforts: ["medium", "high"] },
        { id: "gemini-pro-orchestrator-neon", name: "Orchestrator · Neon", efforts: [] },
        { id: "gemini-pro-orchestrator", name: "Orchestrator · Carbon", efforts: [] },
      ]);
    });
});

describe("Antigravity tools and MCP detection", () => {
  test("maps plan handoffs, call_mcp_tool, native PascalCase tools and Run titles", () => {
    const map = (call: ToolCallPayload): ToolBody["payload"] =>
      mapAntigravityTool(call, mapToolCall(call)).body.payload;

    expect(map({
      toolCallId: "tc-exit",
      title: "Run exit_plan_mode",
      rawInput: { plan: "# Refactor Plan\n\nStep 1." },
      status: "completed",
    })).toMatchObject({
      family: "agent",
      label: "Handed plan to executor · Refactor Plan",
      output: "# Refactor Plan\n\nStep 1.",
    });

    expect(map({
      toolCallId: "tc-enter",
      title: "Run enter_plan_mode",
      rawInput: { reason: "Verification failed twice." },
      status: "completed",
    })).toMatchObject({
      family: "agent",
      label: "Returned to planner for review",
      output: "Verification failed twice.",
    });

    expect(map({
      toolCallId: "tc-mgmt",
      title: "Run manage_subagents",
      status: "completed",
    }).label).toBe("manage_subagents");

    expect(map({
      toolCallId: "tc-mcp",
      title: "call_mcp_tool",
      rawInput: { ServerName: "koyo_716e0def", ToolName: "tab_list" },
      status: "completed",
    })).toMatchObject({
      family: "mcp",
      server: "koyo_716e0def",
      label: "koyo_716e0def: tab_list",
    });

    expect(map({
      toolCallId: "tc-cmd",
      title: "run_command",
      rawInput: { CommandLine: "bun test", toolSummary: "Run unit tests" },
      status: "completed",
    })).toMatchObject({ family: "command", label: "Run unit tests" });

    expect(map({
      toolCallId: "tc-read",
      title: "read_file",
      rawInput: { Path: "/repo/README.md" },
      status: "completed",
    })).toMatchObject({ family: "read", files: ["/repo/README.md"], label: "/repo/README.md" });

    expect(map({
      toolCallId: "tc-edit",
      title: "edit_file",
      rawInput: { TargetFile: "/repo/src/main.rs" },
      status: "completed",
    })).toMatchObject({
      family: "edit",
      files: ["/repo/src/main.rs"],
      label: "/repo/src/main.rs",
    });

    expect(antigravityTranscriptTool("call_mcp_tool", {
      ServerName: "koyo_716e0def",
      ToolName: "device_list",
    }).payload).toMatchObject({
      family: "mcp",
      server: "koyo_716e0def",
      label: "koyo_716e0def: device_list",
    });

    expect(antigravityTranscriptTool("read_file", {
      Path: "README.md",
    }).payload.label).toBe("README.md");

    expect(antigravityTranscriptTool("send_message", {
      Recipient: "abc",
    }).payload.label).toBe("send_message: abc");
  });

  test("recognizes koyo_<8hex> MCP calls across naming forms and auto-allows reads", async () => {
    const cases: ToolCallPayload[] = [
      { toolCallId: "c1", title: "mcp__koyo_ebe301f1__device_list", kind: "other" },
      { toolCallId: "c2", title: "koyo_716e0def:tab_list", kind: "other" },
      {
        toolCallId: "c3",
        title: "call_mcp_tool",
        rawInput: { ServerName: "koyo_716e0def", ToolName: "tab_list" },
      },
    ];
    for (const toolCall of cases) {
      const sink = new Sink();
      const result = await answerPermission({
        sessionId: "s1",
        toolCall,
        options: OPTIONS,
      }, {
        mode: "ask",
        nativeAutoActive: false,
        sink,
        signal: new AbortController().signal,
        koyoTool: antigravityKoyoTool,
        onDeclined: () => {},
        onCancel: () => {},
      });
      expect(result).toEqual({ outcome: { outcome: "selected", optionId: "once" } });
      expect(sink.asked).toHaveLength(0);
    }

    const askSink = new Sink();
    const pending = answerPermission({
      sessionId: "s1",
      toolCall: {
        toolCallId: "tc-run",
        title: "run_command",
        kind: "execute",
        rawInput: { CommandLine: "git status", toolSummary: "Check git status" },
      },
      options: OPTIONS,
    }, {
      mode: "ask",
      nativeAutoActive: false,
      sink: askSink,
      signal: new AbortController().signal,
      mapTool: mapAntigravityTool,
      onDeclined: () => {},
      onCancel: () => {},
    });
    expect(askSink.asked[0]?.payload).toMatchObject({
      kind: "approval",
      family: "command",
      detail: "git status",
    });
    askSink.asked[0]?.answer({ kind: "approval", decision: "allow", message: null });
    expect(await pending).toEqual({ outcome: { outcome: "selected", optionId: "once" } });
  });
});

describe("Antigravity elicitation parser", () => {
  test("folds qN/qN_other pairs in numeric order with multi-select support", async () => {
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
    }, sink, new AbortController().signal, parseAntigravityElicitation);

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
