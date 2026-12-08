import { existsSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";

import { afterEach, describe, expect, test } from "bun:test";

import type { Launch } from "../../src/protocol/cli";
import { claudeReport } from "../../src/providers/claude/cli";
import { type ClaudeDeps, ClaudeProvider } from "../../src/providers/claude/provider";
import type { CliReport } from "../../src/providers/cli";
import type { Config } from "../../src/providers/provider";
import { NOTHING } from "../../src/providers/shared/given";
import {
  KOYO_PROMPT,
  KOYO_READS,
  KOYO_TOOLS_PROMPT,
} from "../../src/providers/shared/prompts";
import { cliChat as chat, DATA, KOYO, koyoSettings, ready } from "../support/cli";
import { harnessAt, nowhere } from "../support/harness";
import { PLACES } from "../support/places";
import { ENV } from "../support/provider";
import { removeScratch, scratch } from "../support/scratch";

afterEach(removeScratch);

const CLAUDE = "/opt/homebrew/bin/claude";
const CONVERSATION = "5f3c1922-184d-4aff-9dd0-4fcf51c3913f";

const settings = koyoSettings;

/** A provider told `config`, whose conversations on disk are `onDisk`. */
function provider(config: Config, deps: Partial<ClaudeDeps> = {}): ClaudeProvider {
  const claude = new ClaudeProvider({
    environment: async () => await Promise.resolve(ENV),
    given: () => NOTHING,
    onHost: false,
    harness: harnessAt(CLAUDE, "2.1.333"),
    places: PLACES,
    resumable: async () => await Promise.resolve(false),
    ...deps,
  });
  claude.setConfig(config);
  return claude;
}

/** The arguments of a launch that wasn't refused. */
function args(launch: Launch): readonly string[] {
  return ready(launch).args;
}

/** The arguments Koyo's tools add, with Claude's files in `files`. */
function tools(files: string): string[] {
  return [
    `--mcp-config=${join(files, "mcp.json")}`,
    `--allowedTools=${KOYO_READS.map((name) => `mcp__koyo__${name}`).join(",")}`,
    "--disallowedTools=EnterWorktree,ExitWorktree,mcp__koyo__worktree_delete,mcp__koyo__app_launch",
  ];
}

describe("starting Claude Code as a chat", () => {
  test("a new chat starts a conversation with Koyo's tools, words and reporter", async () => {
    const started = chat();
    const launch = await provider(settings()).cli.launch(started);
    expect(launch).toMatchObject({ state: "ready", program: CLAUDE, env: ENV });
    expect(args(launch)).toStrictEqual([
      ...tools(started.files),
      "--append-system-prompt-file",
      join(started.files, "instructions.md"),
      "--plugin-dir",
      join(started.files, "plugin"),
    ]);
  });

  test("what the person asked as they opened it is its first message", async () => {
    const started = chat({ ask: "--help me fix the build" });
    const launch = await provider(settings({ koyoTools: null })).cli.launch(started);
    expect(args(launch)).toStrictEqual([
      "--plugin-dir",
      join(started.files, "plugin"),
      "--",
      "--help me fix the build",
    ]);
  });

  test("a chat whose conversation is on disk resumes it", async () => {
    const asked: string[] = [];
    const claude = provider(settings({ koyoTools: null }), {
      resumable: async (conversation, cwd) => {
        asked.push(`${conversation} in ${cwd}`);
        return await Promise.resolve(true);
      },
    });
    const started = chat({ conversation: CONVERSATION });
    const resumed = args(await claude.cli.launch(started));
    expect(resumed.slice(0, 2)).toStrictEqual(["--resume", CONVERSATION]);
    expect(asked).toStrictEqual([`${CONVERSATION} in /work`]);
  });

  test("a chat whose conversation is gone from disk starts a new one", async () => {
    const started = chat({ conversation: CONVERSATION });
    const launch = await provider(settings({ koyoTools: null })).cli.launch(started);
    expect(args(launch)).toStrictEqual(["--plugin-dir", join(started.files, "plugin")]);
  });

  test("with Koyo's tools off it has no server, no tool lists and no instructions", async () => {
    const started = chat();
    const launch = await provider(settings({ koyoTools: null })).cli.launch(started);
    expect(args(launch)).toStrictEqual(["--plugin-dir", join(started.files, "plugin")]);
  });

  test("with Koyo's instructions off it keeps the tools and adds no instructions", async () => {
    const started = chat();
    const launch = await provider(settings({ instructions: false })).cli.launch(started);
    expect(args(launch)).toStrictEqual([
      ...tools(started.files),
      "--plugin-dir",
      join(started.files, "plugin"),
    ]);
  });

  test("its mode, model and effort follow the settings, the person's arguments last", async () => {
    const own = ["--append-system-prompt", "Answer in Portuguese.", "--model", "sonnet"];
    const config = settings({
      koyoTools: null,
      defaultMode: "ask",
      cli: {
        claude: {
          model: "opus",
          effort: "xhigh",
          mode: "full_access",
          arguments: own,
          environment: { ANTHROPIC_BASE_URL: "https://gateway.example.com", HOME: "/elsewhere" },
        },
      },
    });
    const started = chat();
    const launch = await provider(config).cli.launch(started);
    expect(args(launch)).toStrictEqual([
      "--plugin-dir",
      join(started.files, "plugin"),
      "--permission-mode",
      "bypassPermissions",
      "--model",
      "opus",
      "--effort",
      "xhigh",
      ...own,
    ]);
    expect(launch).toMatchObject({
      env: { ...ENV, ANTHROPIC_BASE_URL: "https://gateway.example.com", HOME: "/elsewhere" },
    });
  });

  test("a provider that names no mode starts in the mode of all chats, if any", async () => {
    const all = await provider(settings({ koyoTools: null, defaultMode: "accept_edits" }))
      .cli.launch(chat());
    expect(args(all).slice(-2)).toStrictEqual(["--permission-mode", "acceptEdits"]);
    const neither = await provider(settings({ koyoTools: null })).cli.launch(chat());
    expect(args(neither)).not.toContain("--permission-mode");
  });

  test("is refused, in words for the person, where Claude Code isn't installed", async () => {
    const launch = await provider(settings(), { harness: nowhere }).cli.launch(chat());
    expect(launch).toStrictEqual({
      state: "refused",
      message: "Claude Code isn't installed. Install it, then open the chat again.",
    });
  });

  test("is refused on a host, in words that say Koyo puts Claude Code there", async () => {
    const onHost = provider(settings(), { onHost: true, harness: nowhere });
    const launch = await onHost.cli.launch(chat());
    expect(launch).toStrictEqual({
      state: "refused",
      message: "Claude Code isn't installed. Koyo puts it here itself, at the version on the Mac "
        + "this host was added from: open the chat again once it's here.",
    });
  });
});

describe("the files a chat's Claude Code is started with", () => {
  test("name the Koyo that started it, and each start leaves them as they were", async () => {
    const claude = provider(settings());
    const started = chat();
    await claude.cli.launch(started);
    const read = (...path: string[]): string => readFileSync(join(started.files, ...path), "utf8");
    expect(JSON.parse(read("mcp.json"))).toStrictEqual({
      mcpServers: {
        koyo: { type: "stdio", command: KOYO, args: ["mcp"], env: { KOYO_DATA_DIR: DATA } },
      },
    });
    expect(read("instructions.md")).toBe(`${KOYO_TOOLS_PROMPT}\n`);
    expect(JSON.parse(read("plugin", ".claude-plugin", "plugin.json")))
      .toMatchObject({ name: "koyo-chat" });
    const hooks: unknown = JSON.parse(read("plugin", "hooks", "hooks.json"));
    const stop = `'${KOYO}' 'cli-chat' 'report' 'claude' 'Stop' '--data-dir' '${DATA}'`;
    expect(hooks).toMatchObject({
      hooks: { Stop: [{ hooks: [{ type: "command", command: stop }] }] },
    });
    const written = statSync(join(started.files, "plugin", "hooks", "hooks.json")).mtimeMs;
    await Bun.sleep(20);
    await claude.cli.launch(started);
    expect(statSync(join(started.files, "plugin", "hooks", "hooks.json")).mtimeMs).toBe(written);
    expect(existsSync(join(started.files, "mcp.json"))).toBe(true);
  });
});

describe("what Koyo adds to a chat's instructions in its own chat view", () => {
  test("is what it's told of Koyo, of Koyo's tools while they're on, and of the plan", () => {
    const told = (config: Config): string => provider(config).instructions();
    const plain = told(settings({ koyoTools: null }));
    expect(plain).toBe(KOYO_PROMPT);
    expect(told(settings())).toBe(`${KOYO_PROMPT}\n\n${KOYO_TOOLS_PROMPT}`);
    expect(told(settings({ koyoTools: null, progress: true })).startsWith(`${KOYO_PROMPT}\n\n`))
      .toBe(true);
    expect(told(settings({ instructions: false }))).toBe(told(settings()));
  });
});

describe("what Claude Code's CLI is, for the settings", () => {
  test("is the command a new chat starts, and the instructions Koyo adds", async () => {
    const files = scratch();
    const status = await provider(settings({ defaultMode: "auto" })).cli.status(files);
    expect(status).toStrictEqual({
      program: CLAUDE,
      adds: [
        ...tools(files),
        "--append-system-prompt-file",
        join(files, "instructions.md"),
        "--plugin-dir",
        join(files, "plugin"),
      ],
      arguments: ["--permission-mode", "auto"],
      setup: null,
      instructions: KOYO_TOOLS_PROMPT,
      marksTitle: true,
      takesChoices: true,
    });
    expect(existsSync(join(files, "plugin"))).toBe(false);
  });

  test("has no instructions while Koyo's tools are off, and is none without the CLI", async () => {
    const off = await provider(settings({ koyoTools: null })).cli.status(scratch());
    expect(off?.instructions).toBeNull();
    expect(await provider(settings(), { harness: nowhere }).cli.status(scratch())).toBeNull();
  });
});

describe("what Claude Code's hooks say of a chat", () => {
  test("a conversation starts idle, under its id", () => {
    expect(claudeReport("SessionStart", { session_id: CONVERSATION, source: "startup" }))
      .toEqual({ conversation: CONVERSATION, state: "idle", output: "" });
  });

  test("a conversation compacted under a turn changes its id and not what the chat does", () => {
    expect(claudeReport("SessionStart", { session_id: CONVERSATION, source: "compact" }))
      .toEqual({ conversation: CONVERSATION, output: "" });
  });

  test("a turn is at work from its prompt, through its tools, to its end", () => {
    for (const hook of ["UserPromptSubmit", "PostToolUse", "PostToolUseFailure"]) {
      expect(claudeReport(hook, { session_id: CONVERSATION })).toEqual({
        state: "working",
        output: "",
      });
    }
    const stop = { session_id: CONVERSATION, last_assistant_message: "## Done\n\nAll **green**." };
    expect(claudeReport("Stop", stop)).toEqual({ state: "idle", said: "Done", output: "" });
    expect(claudeReport("StopFailure", {})).toEqual({ state: "idle", output: "" });
  });

  test("a turn's end says what it left running beside it, agents apart from the rest", () => {
    const shell = { id: "b1", type: "shell", status: "running", command: "sleep 45" };
    const agent = { id: "a1", type: "subagent", status: "running" };
    const done = { id: "b2", type: "shell", status: "completed" };
    const left = { session_id: CONVERSATION, background_tasks: [shell, agent, done] };
    expect(claudeReport("Stop", left))
      .toEqual({ state: "idle", beside: { subagents: 1, tasks: 1 }, output: "" });
    expect(claudeReport("SubagentStop", { ...left, background_tasks: [shell] }))
      .toEqual({ beside: { subagents: 0, tasks: 1 }, output: "" });
    const kept = { id: "m1", type: "monitor", status: "running", ambient: true };
    expect(claudeReport("PostToolUse", { ...left, background_tasks: [kept, shell] }))
      .toEqual({ state: "working", beside: { subagents: 0, tasks: 1 }, output: "" });
    expect(claudeReport("Stop", { ...left, background_tasks: [] }))
      .toEqual({ state: "idle", beside: { subagents: 0, tasks: 0 }, output: "" });
  });

  test("it needs the person while it waits on a permission or a question", () => {
    const waits: CliReport = { state: "needs_you", output: "" };
    expect(claudeReport("PermissionRequest", { tool_name: "Bash" })).toEqual(waits);
    expect(claudeReport("Elicitation", {})).toEqual(waits);
    expect(claudeReport("Notification", { notification_type: "permission_prompt" }))
      .toEqual(waits);
    expect(claudeReport("Notification", { notification_type: "idle_prompt" }))
      .toEqual({ state: "idle", output: "" });
    expect(claudeReport("Notification", { notification_type: "auth_success" }))
      .toEqual({ output: "" });
  });

  test("it ends with the CLI, and not as the person clears or switches the conversation", () => {
    expect(claudeReport("SessionEnd", { reason: "prompt_input_exit" }))
      .toEqual({ state: "ended", output: "" });
    expect(claudeReport("SessionEnd", { reason: "clear" })).toEqual({ output: "" });
    expect(claudeReport("SessionEnd", { reason: "resume" })).toEqual({ output: "" });
  });

  test("a hook Koyo doesn't know says nothing, a payload it can't read only the event", () => {
    expect(claudeReport("WorktreeCreate", {})).toEqual({ output: "" });
    expect(claudeReport("Stop", null)).toEqual({ state: "idle", output: "" });
  });
});
