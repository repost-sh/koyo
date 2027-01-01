import { writeFileSync } from "node:fs";
import { join } from "node:path";

import { afterEach, describe, expect, test } from "bun:test";

import { mapToolCall } from "../../src/providers/acp/mapping";
import { grokAcpArgs, grokDefaultMode } from "../../src/providers/grok/meta";
import { mapGrokTool } from "../../src/providers/grok/tools";
import type { SessionSpec } from "../../src/providers/provider";
import { removeScratch, scratch } from "../support/scratch";

afterEach(removeScratch);

describe("Grok permissions and tool mapping", () => {
  test("reads default permission_mode from Grok config.toml", async () => {
    const dir = scratch();
    writeFileSync(join(dir, "config.toml"), "[ui]\npermission_mode = \"always-approve\"\n");
    expect(await grokDefaultMode({ GROK_HOME: dir })).toBe("full_access");
    writeFileSync(join(dir, "config.toml"), "[ui]\npermission_mode = \"auto\"\n");
    expect(await grokDefaultMode({ GROK_HOME: dir })).toBe("auto");
    writeFileSync(join(dir, "config.toml"), "[ui]\npermission_mode = \"ask\"\n");
    expect(await grokDefaultMode({ GROK_HOME: dir })).toBe("ask");
  });

  test("adds --always-approve to ACP args only in full_access", () => {
    expect(grokAcpArgs()).not.toContain("--always-approve");
    const baseSpec: SessionSpec = {
      threadId: "t-1",
      cwd: "/work/demo",
      sessionId: null,
      resume: false,
      resumeAt: null,
      model: null,
      effort: null,
      fast: false,
      permission: "full_access",
      plan: false,
      progress: false,
      instructions: false,
      koyoTools: null,
      additionalDirectories: [],
      brief: null,
    };
    expect(grokAcpArgs(baseSpec)).toContain("--always-approve");
    expect(grokAcpArgs({ ...baseSpec, permission: "auto" })).not.toContain("--always-approve");
  });

  test("preserves command on mapped terminal tool calls for approval prompts", () => {
    const call = {
      toolCallId: "tc-1",
      title: "run_terminal_command",
      rawInput: { command: "git status", description: "Check repo" },
    };
    const mapped = mapGrokTool(call, mapToolCall(call));
    expect(mapped.command).toBe("git status");
    expect(mapped.body.payload.label).toBe("Check repo");
  });
});
