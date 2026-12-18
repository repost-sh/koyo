import type { PermissionMode, SDKRateLimitInfo } from "@anthropic-ai/claude-agent-sdk";
import { afterEach, describe, expect, test } from "bun:test";

import type { Mode } from "../../src/protocol/model";
import { KOYO_PROMPT, KOYO_TOOLS_PROMPT } from "../../src/providers/shared/prompts";
import { ENVIRONMENT_BRIEF } from "../../src/setup/brief";
import {
  assistant,
  init,
  message,
  rateLimit,
  success,
  textBlock,
} from "../fixtures/claude/frames";
import { backgroundTasks } from "../fixtures/claude/tasks";
import { settle } from "../support/wait";
import { bench, closeBenches, INITIALIZED, spec } from "./support";

afterEach(closeBenches);

const FRESH = "The earlier conversation wasn't available, so Claude starts this one fresh.";

describe("a session's options", () => {
  test("run Claude Code's prompt on the person's CLI, streaming, in the chat's mode", async () => {
    const opened = spec({ model: "claude-opus-5-5", effort: "high" });
    const query = await bench(opened).query();
    expect(query.options).toMatchObject({
      pathToClaudeCodeExecutable: "/opt/homebrew/bin/claude",
      cwd: "/work/rec-cwd",
      sessionId: opened.sessionId,
      systemPrompt: { type: "preset", preset: "claude_code", append: KOYO_PROMPT },
      includePartialMessages: true,
      extraArgs: { "thinking-display": "summarized" },
      model: "claude-opus-5-5",
      effort: "high",
      permissionMode: "default",
      toolConfig: { askUserQuestion: { previewFormat: "markdown" } },
    });
    expect(typeof query.options.canUseTool).toBe("function");
    expect(typeof query.options.spawnClaudeCodeProcess).toBe("function");
    expect(query.options.resume).toBeUndefined();
    expect(query.options.allowDangerouslySkipPermissions).toBeUndefined();
    expect(query.options.settings).toBeUndefined();
  });

  test("start the CLI installing the enabled plugins before the first turn", async () => {
    const query = await bench(spec()).query();
    expect(query.options.env).toEqual({
      PATH: "/usr/bin:/bin",
      HOME: "/Users/dev",
      CLAUDE_CODE_SYNC_PLUGIN_INSTALL: "1",
    });
  });

  test.each<[Mode, PermissionMode]>([
    ["ask", "default"],
    ["accept_edits", "acceptEdits"],
    ["auto", "auto"],
  ])("ask for %s as %s, approving through the person", async (mode, permissionMode) => {
    const query = await bench(spec({ permission: mode })).query();
    expect(query.options.permissionMode).toBe(permissionMode);
    expect(typeof query.options.canUseTool).toBe("function");
  });

  test("in Full access bypass permissions, which the session allows, asking no one", async () => {
    const query = await bench(spec({ permission: "full_access" })).query();
    expect(query.options.permissionMode).toBe("bypassPermissions");
    expect(query.options.allowDangerouslySkipPermissions).toBe(true);
    expect(query.options.canUseTool).toBeUndefined();
  });

  test("in plan mode ask for plan, approving through the person in any mode", async () => {
    const query = await bench(spec({ permission: "full_access", plan: true })).query();
    expect(query.options.permissionMode).toBe("plan");
    expect(typeof query.options.canUseTool).toBe("function");
  });

  test("with no mode leave it to Claude's settings", async () => {
    const query = await bench(spec({ permission: null })).query();
    expect("permissionMode" in query.options).toBe(false);
  });

  test("in fast mode turn it on", async () => {
    const query = await bench(spec({ fast: true })).query();
    expect(query.options.settings).toEqual({ fastMode: true });
  });

  test("resume a conversation with turns on disk", async () => {
    const opened = spec({ resume: true });
    const made = bench(opened, { resumable: true });
    const query = await made.query();
    expect(query.options.resume).toBe(opened.sessionId);
    expect(query.options.sessionId).toBeUndefined();
    expect(made.sink.of("notice")).toEqual([]);
  });

  test("start fresh, with the same id, when the conversation has no turns to resume", async () => {
    const opened = spec({ resume: true });
    const made = bench(opened, { resumable: false });
    const query = await made.query();
    expect(query.options.resume).toBeUndefined();
    expect(query.options.sessionId).toBe(opened.sessionId);
    expect(made.sink.of("notice")).toEqual([{ type: "notice", level: "warning", text: FRESH }]);
  });
});

describe("Koyo's tools in a session", () => {
  const KOYO = "/Applications/Koyo.app/Contents/MacOS/koyo";
  const HERE = { command: KOYO, args: ["mcp"] };

  test("are Koyo's own server naming the chat, its reads allowed, Claude's worktrees taken away",
    async () => {
      const opened = spec({ koyoTools: HERE });
      const { options } = await bench(opened).query();
      expect(options.mcpServers).toEqual({
        koyo: { type: "stdio", command: KOYO, args: ["mcp"], env: { KOYO_CHAT: opened.threadId } },
      });
      expect(options.allowedTools).toContain("mcp__koyo__terminal_read");
      expect(options.allowedTools).toContain("mcp__koyo__browser_snapshot");
      expect(options.allowedTools).not.toContain("mcp__koyo__worktree_create");
      expect(options.allowedTools).not.toContain("mcp__koyo__terminal_send");
      expect(options.disallowedTools).toEqual([
        "EnterWorktree",
        "ExitWorktree",
        "mcp__koyo__worktree_delete",
        "mcp__koyo__app_launch",
      ]);
      expect(options.systemPrompt).toEqual({
        type: "preset",
        preset: "claude_code",
        append: `${KOYO_PROMPT}\n\n${KOYO_TOOLS_PROMPT}`,
      });
    });

  test("aren't there while they're off, nor said", async () => {
    const { options } = await bench(spec({ koyoTools: null })).query();
    expect(options.mcpServers).toBeUndefined();
    expect(options.allowedTools).toBeUndefined();
    expect(options.disallowedTools).toBeUndefined();
    expect(options.systemPrompt)
      .toEqual({ type: "preset", preset: "claude_code", append: KOYO_PROMPT });
  });

  test("stay while Koyo's instructions are off, which leave Claude Code's own prompt alone",
    async () => {
      const { options } = await bench(spec({ koyoTools: HERE, instructions: false })).query();
      expect(options.mcpServers).toHaveProperty("koyo");
      expect(options.systemPrompt).toEqual({ type: "preset", preset: "claude_code" });
    });
});

describe("a chat's brief", () => {
  test("follows Claude Code's own prompt, Koyo's instructions on or off, resumed or not",
    async () => {
      const on = await bench(spec({ brief: "environment" })).query();
      expect(on.options.systemPrompt).toEqual({
        type: "preset",
        preset: "claude_code",
        append: `${KOYO_PROMPT}\n\n${ENVIRONMENT_BRIEF}`,
      });
      const resumed = spec({ brief: "environment", instructions: false, resume: true });
      const off = await bench(resumed, { resumable: true }).query();
      expect(off.options.resume).toBe(resumed.sessionId);
      expect(off.options.systemPrompt)
        .toEqual({ type: "preset", preset: "claude_code", append: ENVIRONMENT_BRIEF });
    });
});

describe("a session gone back in its conversation", () => {
  test("resumes from the entry it went back to", async () => {
    const opened = spec({ resume: true, resumeAt: "entry" });
    const query = await bench(opened, { resumable: true }).query();
    expect(query.options.resumeSessionAt).toBe("entry");
  });

  test("has nothing to go back in, when it's starting fresh", async () => {
    const opened = spec({ resume: true, resumeAt: "entry" });
    const query = await bench(opened, { resumable: false }).query();
    expect(query.options.resumeSessionAt).toBeUndefined();
  });
});

describe("the session's init", () => {
  test("says the mode and model in force, no mode in plan, and the folder's commands", async () => {
    const made = bench();
    const { promptId, query } = await made.turn();
    query.send(init("default", { echo: [promptId] }));
    query.send(init("plan", { echo: [promptId] }));
    await settle();
    expect(made.sink.of("session.ready")).toEqual([
      { type: "session.ready", mode: "ask", model: "claude-haiku-5-5" },
      { type: "session.ready", mode: null, model: "claude-haiku-5-5" },
    ]);
    expect(made.commands).toEqual([{ cwd: "/work/rec-cwd", names: ["review"] }]);
  });
});

describe("the limits a session tells", () => {
  test("name the model of the reply before them, a subagent's too, and none unlisted", async () => {
    const made = bench();
    const fable = { value: "fable", displayName: "Fable 5.2", description: "", resolvedModel: "f" };
    made.initialized = { ...INITIALIZED, models: [...INITIALIZED.models, fable] };
    const { promptId, query } = await made.turn();
    const claimed = { usage_scope: "264d05e766ec", utilization: 0.57, resets_at: 1_798_099_200 };
    const limited: SDKRateLimitInfo & { usageScopes: unknown } = {
      status: "allowed",
      usageScopes: { claimed, others: {} },
    };
    query.send(
      init("default", { echo: [promptId] }),
      assistant(message("msg_1", [textBlock("Found it.")], "f"), { parent: "toolu_1" }),
      rateLimit(limited),
      assistant(message("msg_2", [textBlock("Done.")], "claude-mystery")),
      rateLimit(limited),
      success([promptId]),
    );
    await settle();
    const said = made.sink.of("limits").map(({ limits }) => [limits.claimed, limits.model]);
    expect(said).toEqual([["264d05e766ec", "Fable 5.2"], ["264d05e766ec", null]]);
  });
});

describe("a settings change", () => {
  test("is applied to the live process before the next turn's prompt", async () => {
    const made = bench();
    const query = await made.query();
    expect(made.session.configure({ model: "claude-opus-5-5", effort: "low", fast: true }))
      .toBe("applied");
    expect(made.session.configure({ permission: "accept_edits" })).toBe("applied");
    await made.turn();
    expect(query.controls).toEqual([
      { method: "setModel", model: "claude-opus-5-5" },
      { method: "applyFlagSettings", flags: { effortLevel: "low" } },
      { method: "applyFlagSettings", flags: { fastMode: true } },
      { method: "setPermissionMode", mode: "acceptEdits" },
    ]);
    expect(query.journal.at(-1)).toBe("prompt");
  });

  test("the live process can't take says so at once", async () => {
    const made = bench();
    await made.query();
    expect(made.session.configure({ model: null })).toBe("reopen");
    expect(made.session.configure({ effort: null })).toBe("reopen");
    expect(made.session.configure({ permission: "full_access" })).toBe("reopen");
    const bypassing = bench(spec({ permission: "full_access" }));
    await bypassing.query();
    expect(bypassing.session.configure({ permission: "ask" })).toBe("reopen");
    expect(bypassing.session.configure({ plan: true })).toBe("reopen");
  });

  test("to no mode returns to the one Claude's settings chose", async () => {
    const made = bench(spec({ permission: null }));
    const { promptId, query } = await made.turn();
    query.send(init("acceptEdits", { echo: [promptId] }), success([promptId]));
    await settle();
    expect(made.session.configure({ plan: true })).toBe("applied");
    expect(made.session.configure({ plan: false })).toBe("applied");
    await settle();
    expect(query.controls).toEqual([
      { method: "setPermissionMode", mode: "plan" },
      { method: "setPermissionMode", mode: "acceptEdits" },
    ]);
  });

  test("the process failed to take restarts it, resumed, before the next turn", async () => {
    const made = bench(spec(), { resumable: true });
    const first = await made.turn();
    first.query.send(init("default", { echo: [first.promptId] }), success([first.promptId]));
    await settle();
    first.query.refuses = true;
    expect(made.session.configure({ model: "claude-opus-5-5" })).toBe("applied");
    await settle();
    const second = await made.turn("Go on.");
    expect(made.queries).toHaveLength(2);
    expect(first.query.closed).toBe(true);
    expect(second.query).not.toBe(first.query);
    expect(second.query.options.model).toBe("claude-opus-5-5");
    expect(second.query.options.resume).toBe(first.query.options.sessionId);
    expect(made.sink.of("session.ended")).toEqual([]);
  });
});

describe("a switch of the Claude account in use", () => {
  test("restarts the process, resumed, before the next turn, and never cuts the one running",
    async () => {
      const made = bench(spec(), { resumable: true });
      const first = await made.turn();
      first.query.send(init("default", { echo: [first.promptId] }));
      await settle();
      made.given = JSON.stringify({ CLAUDE_CODE_OAUTH_TOKEN: "sk-ant-oat01-bob" });
      await settle();
      expect(first.query.closed).toBe(false);
      first.query.send(success([first.promptId]));
      await settle();
      expect(made.sink.of("turn.finished")).toMatchObject([{ outcome: "completed" }]);
      expect(made.queries).toHaveLength(1);
      const second = await made.turn("Go on.");
      expect(made.queries).toHaveLength(2);
      expect(first.query.closed).toBe(true);
      expect(second.query.options.resume).toBe(first.query.options.sessionId);
      second.query.send(init("default", { echo: [second.promptId] }), success([second.promptId]));
      await settle();
      const third = await made.turn("And then?");
      expect(third.query).toBe(second.query);
      expect(made.sink.of("session.ended")).toEqual([]);
    });

  test("leaves the limits each process tells named for the account it was started as",
    async () => {
      const made = bench(spec(), { resumable: true });
      const first = await made.turn();
      first.query.send(init("default", { echo: [first.promptId] }));
      await settle();
      made.given = JSON.stringify({ CLAUDE_CODE_OAUTH_TOKEN: "sk-ant-oat01-ana" });
      made.account = "ana@example.com";
      first.query.send(rateLimit({ status: "allowed" }), success([first.promptId]));
      await settle();
      const second = await made.turn("Go on.");
      second.query.send(init("default", { echo: [second.promptId] }));
      second.query.send(rateLimit({ status: "allowed" }), success([second.promptId]));
      await settle();
      expect(made.sink.of("limits").map((event) => event.limits.account))
        .toEqual([null, "ana@example.com"]);
    });
});

describe("what a session runs in the background", () => {
  test("goes with a process that restarts", async () => {
    const made = bench(spec(), { resumable: true });
    const first = await made.turn();
    first.query.send(init("default", { echo: [first.promptId] }), success([first.promptId]));
    first.query.send(backgroundTasks({ type: "local_bash" }));
    await settle();
    first.query.refuses = true;
    made.session.configure({ model: "claude-opus-5-5" });
    await settle();
    await made.turn("Go on.");
    await settle();
    expect(made.sink.of("background").map((event) => event.tasks)).toEqual([1, 0]);
  });
});

describe("a session's end", () => {
  test("says why the CLI failed, with what it wrote on stderr before anything else", async () => {
    const made = bench();
    const query = await made.query();
    const spawned = query.options.spawnClaudeCodeProcess?.({
      command: "/bin/sh",
      args: ["-c", "echo 'Not logged in. Run claude to sign in.' >&2"],
      cwd: process.cwd(),
      env: {},
      signal: new AbortController().signal,
    });
    await new Promise<void>((resolve) => {
      spawned?.once("exit", () => {
        resolve();
      });
    });
    await settle(3);
    query.end(new Error("Claude Code process exited with code 1"));
    await settle();
    expect(made.sink.of("session.ended")).toEqual([{
      type: "session.ended",
      error: "Claude Code process exited with code 1\nNot logged in. Run claude to sign in.",
    }]);
  });

  test("on close is no error", async () => {
    const made = bench();
    const query = await made.query();
    await made.session.close();
    await settle();
    expect(query.closed).toBe(true);
    expect(made.sink.of("session.ended")).toEqual([{ type: "session.ended", error: null }]);
  });
});
