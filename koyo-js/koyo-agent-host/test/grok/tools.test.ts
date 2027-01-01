import { describe, expect, test } from "bun:test";

import { mapToolCall } from "../../src/providers/acp/mapping";
import { grokKoyoTool, mapGrokTool } from "../../src/providers/grok/tools";

describe("Grok tool mapping", () => {
  test("preserves spawn_subagent identity when update title contains 'review'", () => {
    const startCall = {
      toolCallId: "tc-sub-1",
      title: "spawn_subagent",
      rawInput: { description: "Reuse review of last 3 commits", prompt: "Inspect diff" },
      _meta: { "x.ai/tool": { version: 1, name: "spawn_subagent", kind: "other" } },
    };
    const first = mapGrokTool(startCall, mapToolCall(startCall));
    expect(first.body.payload).toMatchObject({
      name: "spawn_subagent",
      family: "agent",
      label: "Reuse review of last 3 commits",
    });

    const updateCall = {
      toolCallId: "tc-sub-1",
      kind: "other",
      title: "Reuse review of last 3 commits",
      rawInput: { variant: "Task", prompt: "Inspect diff" },
    };
    const second = mapGrokTool(updateCall, mapToolCall(updateCall, first.body), first.body);
    expect(second.body.payload).toMatchObject({
      name: "spawn_subagent",
      family: "agent",
      label: "Reuse review of last 3 commits",
    });
  });

  test("maps read_file, search_replace, write, and run_terminal_command", () => {
    const readCall = {
      toolCallId: "tc-read",
      title: "read_file",
      rawInput: { target_file: "src/app.ts" },
    };
    expect(mapGrokTool(readCall, mapToolCall(readCall)).body.payload).toMatchObject({
      family: "read",
      label: "src/app.ts",
      files: ["src/app.ts"],
    });

    const editCall = {
      toolCallId: "tc-edit",
      title: "search_replace",
      rawInput: { file_path: "src/app.ts", old_string: "a\n", new_string: "b\n" },
    };
    const editMapped = mapGrokTool(editCall, mapToolCall(editCall));
    expect(editMapped.body.payload.family).toBe("edit");
    expect(editMapped.body.payload.files).toEqual(["src/app.ts"]);
    expect(editMapped.body.payload.patch).toHaveLength(1);

    const writeCall = {
      toolCallId: "tc-write",
      title: "write",
      rawInput: { file_path: "src/new.ts", content: "export const x = 1;\n" },
    };
    const writeMapped = mapGrokTool(writeCall, mapToolCall(writeCall));
    expect(writeMapped.body.payload.family).toBe("edit");
    expect(writeMapped.body.payload.patch?.[0]?.lines).toEqual(["+export const x = 1;"]);

    const cmdCall = {
      toolCallId: "tc-cmd",
      title: "run_terminal_command",
      rawInput: { command: "git status", description: "Check working tree" },
    };
    expect(mapGrokTool(cmdCall, mapToolCall(cmdCall)).body.payload).toMatchObject({
      family: "command",
      label: "Check working tree",
    });
  });

  test("detects Grok's double-underscore MCP tools and Koyo's own MCP server", () => {
    const koyoCall = {
      toolCallId: "tc-koyo",
      title: "koyo__tab_open",
      rawInput: { url: "https://example.com" },
    };
    expect(grokKoyoTool(koyoCall, "koyo__tab_open")).toBe("tab_open");
    expect(mapGrokTool(koyoCall, mapToolCall(koyoCall)).body.payload).toMatchObject({
      family: "mcp",
      server: "koyo",
      label: "koyo: tab_open",
    });

    const proxyCall = {
      toolCallId: "tc-proxy",
      title: "use_tool",
      rawInput: { tool_name: "koyo__browser_snapshot" },
    };
    expect(grokKoyoTool(proxyCall, "use_tool")).toBe("browser_snapshot");
  });
});
