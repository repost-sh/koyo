import { spawnSync } from "node:child_process";
import { cpSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { afterEach, describe, expect, test } from "bun:test";
import { z } from "zod";

import {
  antigravityCliInstructions,
  antigravityReport,
} from "../../src/providers/antigravity/cli";
import { AntigravityProvider } from "../../src/providers/antigravity/provider";
import type { ProviderCli } from "../../src/providers/cli";
import { GeminiCliProvider } from "../../src/providers/gemini/provider";
import { type Config, DEFAULT_CONFIG } from "../../src/providers/provider";
import type { Env } from "../../src/providers/shared/environment";
import { KOYO_TOOLS_PROMPT } from "../../src/providers/shared/prompts";
import { cliChat as chat, cliOf, DATA, KOYO } from "../support/cli";
import { harnessAt } from "../support/harness";
import { PLACES } from "../support/places";
import { ENV } from "../support/provider";
import { removeScratch, scratch } from "../support/scratch";

afterEach(removeScratch);

const AGY = "/usr/local/bin/agy";
const CONVERSATION = "8c1f0a52-11d2-4c0e-9a57-3f6f5a1d2b90";
const PROFILE = {
  id: "work",
  dir: "/profiles/work",
  authMethod: null,
  gcpProject: null,
  gcpLocation: null,
};

/** A stand-in for `agy plugin`: the plugins it has, and each command it was given. */
class Agy {
  readonly ran: string[][] = [];
  plugins: { name: string; enabled: boolean; path: string }[] = [];

  /** Runs `agy` with `args`, as `agy plugin` answers and changes what it has. */
  readonly run = async (_: string, args: readonly string[]): Promise<string> => {
    this.ran.push([...args]);
    const [, verb, target] = args;
    if (verb === "install" && target !== undefined) {
      const path = join(scratch(), "koyo");
      cpSync(target, path, { recursive: true });
      this.plugins = [{ name: "koyo", enabled: this.plugins[0]?.enabled ?? true, path }];
    } else if (verb === "enable") {
      this.plugins = this.plugins.map((plugin) => ({ ...plugin, enabled: true }));
    } else if (verb === "uninstall") {
      this.plugins = [];
    }
    return await Promise.resolve(JSON.stringify(this.plugins));
  };
}

/** The CLI of a provider told `config`, which runs in `env`, its own commands taken by `agy`. */
function provider(config: Config = DEFAULT_CONFIG, env: Env = ENV, agy = new Agy()): ProviderCli {
  const antigravity = new AntigravityProvider({
    environment: async () => await Promise.resolve(env),
    onHost: false,
    harness: harnessAt(AGY),
    places: PLACES,
    run: agy.run,
  });
  antigravity.setConfig(config);
  return cliOf(antigravity);
}

/** An environment whose home holds the person's own `agy` settings, `settings`. */
function home(settings: unknown): Env {
  const dir = scratch();
  mkdirSync(join(dir, ".gemini", "antigravity-cli"), { recursive: true });
  writeFileSync(join(dir, ".gemini", "antigravity-cli", "settings.json"), JSON.stringify(settings));
  return { PATH: "/usr/bin:/bin", HOME: dir };
}

describe("starting agy as a chat", () => {
  test("a new chat starts with the session's settings, whose title command reports", async () => {
    const started = chat();
    const settings = join(started.files, "settings.json");
    expect(await provider().launch(started)).toStrictEqual({
      state: "ready",
      program: AGY,
      args: ["--settings", settings],
      env: ENV,
    });
    const title = `'${KOYO}' 'cli-chat' 'report' 'antigravity' 'title' '--data-dir' '${DATA}'`;
    expect(JSON.parse(readFileSync(settings, "utf8")))
      .toStrictEqual({ title: { type: "command", command: title } });
  });

  test("what the person asked as they opened it is its first message", async () => {
    const started = chat({ ask: "Fix the build" });
    expect(await provider().launch(started)).toMatchObject({
      args: ["--settings", join(started.files, "settings.json"), "--prompt-interactive",
        "Fix the build"],
    });
  });

  test("a chat in a conversation resumes it, as Koyo's settings say", async () => {
    const config: Config = {
      ...DEFAULT_CONFIG,
      koyoTools: KOYO,
      defaultMode: "auto",
      cli: {
        antigravity: {
          model: "gemini-4-neon",
          effort: "high",
          mode: null,
          arguments: ["--add-dir", "/docs"],
          environment: { GOOGLE_CLOUD_PROJECT: "mine" },
        },
      },
    };
    const started = chat({ conversation: CONVERSATION });
    expect(await provider(config).launch(started)).toStrictEqual({
      state: "ready",
      program: AGY,
      args: [
        "--conversation",
        CONVERSATION,
        "--settings",
        join(started.files, "settings.json"),
        "--mode",
        "auto",
        "--model",
        "gemini-4-neon",
        "--effort",
        "high",
        "--add-dir",
        "/docs",
      ],
      env: { ...ENV, GOOGLE_CLOUD_PROJECT: "mine" },
    });
  });

  test("each of Koyo's modes is agy's own word, and asking is saying nothing", async () => {
    const mode = async (defaultMode: Config["defaultMode"]): Promise<readonly string[]> => {
      const launch = await provider({ ...DEFAULT_CONFIG, defaultMode }).launch(chat());
      return launch.state === "ready" ? launch.args.slice(2) : [launch.message];
    };
    expect(await mode("ask")).toStrictEqual([]);
    expect(await mode("accept_edits")).toStrictEqual(["--mode", "accept-edits"]);
    expect(await mode("full_access")).toStrictEqual(["--dangerously-skip-permissions"]);
  });

  test("is refused under an isolated profile, which only `agy acp` takes", async () => {
    const isolated = provider({ ...DEFAULT_CONFIG, antigravityProfile: PROFILE });
    const launch = await isolated.launch(chat());
    expect(launch.state === "refused" && launch.message.includes("profile")).toBe(true);
    expect(await isolated.status(scratch())).toBeNull();
  });

  test("its settings show a new chat's command, and that Koyo isn't set up in it", async () => {
    const files = scratch();
    expect(await provider({ ...DEFAULT_CONFIG, koyoTools: KOYO }).status(files)).toStrictEqual({
      program: AGY,
      adds: ["--settings", join(files, "settings.json")],
      arguments: [],
      setup: "needed",
      instructions: null,
      marksTitle: false,
      takesChoices: true,
    });
  });
});

describe("setting Koyo up in agy", () => {
  const config: Config = { ...DEFAULT_CONFIG, koyoTools: KOYO };
  const koyo = { program: KOYO, dataDir: DATA, door: null };
  const read = (folder: string, name: string): unknown =>
    JSON.parse(readFileSync(join(folder, name), "utf8"));

  test("installs Koyo's plugin with agy's own command: a server for chats, a hook", async () => {
    const agy = new Agy();
    const cli = provider(config, ENV, agy);
    const files = scratch();
    await cli.setup?.(true, koyo, files);
    const folder = join(files, "plugin");
    expect(agy.ran.slice(-2)).toStrictEqual([
      ["plugin", "install", folder],
      ["plugin", "enable", "koyo"],
    ]);
    expect(read(folder, "mcp_config.json")).toStrictEqual({
      mcpServers: {
        koyo: { command: KOYO, args: ["mcp", "--chat"], env: { KOYO_DATA_DIR: DATA } },
      },
    });
    const Hook = z.object({ type: z.literal("command"), command: z.string(), timeout: z.number() });
    const { koyo: hooks } = z.object({
      koyo: z.object({
        SessionStart: z.tuple([Hook]),
        PreToolUse: z.tuple([z.object({ matcher: z.string(), hooks: z.tuple([Hook]) })]),
      }),
    }).parse(read(folder, "hooks.json"));
    expect(hooks.PreToolUse[0].matcher).toBe("call_mcp_tool|mcp_koyo_koyo_.*");
    const ran = (hook: z.infer<typeof Hook>, env: Record<string, string>): string =>
      spawnSync("/bin/sh", ["-c", hook.command.replaceAll(KOYO, "/bin/echo")], { env, input: "{}" })
        .stdout.toString().trim();
    for (const [hook, event] of [
      [hooks.SessionStart[0], "SessionStart"],
      [hooks.PreToolUse[0].hooks[0], "PreToolUse"],
    ] as const) {
      expect(ran(hook, {})).toBe("");
      expect(ran(hook, { KOYO_CLI_CHAT: "0192" }))
        .toBe(`cli-chat report antigravity ${event} --data-dir ${DATA}`);
    }
    const instructions = (await cli.status(files))?.instructions ?? "";
    const which = "In this chat, Koyo's MCP server is the one listed as koyo_koyo,";
    expect(instructions).toStartWith(which);
    expect(instructions).toEndWith(KOYO_TOOLS_PROMPT);
  });

  test("a plugin turned off in agy isn't set up, and setting up turns it on", async () => {
    const agy = new Agy();
    const cli = provider(config, ENV, agy);
    const files = scratch();
    await cli.setup?.(true, koyo, files);
    agy.plugins = agy.plugins.map((plugin) => ({ ...plugin, enabled: false }));
    expect(await cli.status(files)).toMatchObject({ setup: "needed", instructions: null });
    await cli.setup?.(true, koyo, files);
    expect(await cli.status(files)).toMatchObject({ setup: "done" });
  });

  test("taking it out uninstalls the plugin, if agy has it", async () => {
    const agy = new Agy();
    const cli = provider(config, ENV, agy);
    const files = scratch();
    await cli.setup?.(false, koyo, files);
    expect(agy.ran).toStrictEqual([["plugin", "list", "--json"]]);
    await cli.setup?.(true, koyo, files);
    await cli.setup?.(false, koyo, files);
    expect(agy.ran.at(-1)).toStrictEqual(["plugin", "uninstall", "koyo"]);
    expect(await cli.status(files)).toMatchObject({ setup: "needed" });
  });

  test("a chat's start brings the plugin another Koyo installed up to its own", async () => {
    const agy = new Agy();
    const cli = provider(config, ENV, agy);
    await cli.setup?.(true, { program: "/old/koyo", dataDir: "/old/data", door: null }, scratch());
    const installs = (): number => agy.ran.filter(([, verb]) => verb === "install").length;
    await cli.launch(chat());
    expect(installs()).toBe(2);
    expect(read(agy.plugins[0]?.path ?? "", "mcp_config.json")).toMatchObject({
      mcpServers: { koyo: { command: KOYO } },
    });
    await cli.launch(chat());
    expect(installs()).toBe(2);
  });

  test("a chat's start installs nothing in an agy Koyo isn't set up in", async () => {
    const agy = new Agy();
    await provider(config, ENV, agy).launch(chat());
    expect(agy.ran).toStrictEqual([["plugin", "list", "--json"]]);
  });
});

describe("what a conversation that starts in agy says of a chat", () => {
  const payload = { conversationId: CONVERSATION, hookEventName: "SessionStart" };

  test("its id, and Koyo's instructions as a system message while the chat has its tools", () => {
    const config: Config = { ...DEFAULT_CONFIG, koyoTools: KOYO };
    const words = antigravityCliInstructions(config);
    expect(words).toContain(KOYO_TOOLS_PROMPT);
    expect(antigravityReport("SessionStart", payload, config, null)).toEqual({
      conversation: CONVERSATION,
      output: JSON.stringify({ injectSteps: [{ systemMessage: { systemMessage: words } }] }),
    });
  });

  test("nothing to add with Koyo's instructions off, or with no tools of Koyo's", () => {
    const off: Config = { ...DEFAULT_CONFIG, koyoTools: KOYO, instructions: false };
    for (const config of [off, DEFAULT_CONFIG]) {
      expect(antigravityReport("SessionStart", payload, config, null))
        .toEqual({ conversation: CONVERSATION, output: "{}" });
    }
  });
});

describe("a tool about to run in an agy chat", () => {
  const through = (server: string, tool: string): unknown => ({
    toolCall: { name: "call_mcp_tool", args: { ServerName: server, ToolName: tool } },
  });
  const decision = (payload: unknown, mode: Config["defaultMode"]): unknown => {
    const answer: unknown = JSON.parse(
      antigravityReport("PreToolUse", payload, DEFAULT_CONFIG, mode).output,
    );
    return z.object({ decision: z.string() }).parse(answer).decision;
  };

  test("one of Koyo's that only reads runs without asking, in any mode", () => {
    for (const mode of [null, "ask", "accept_edits", "auto"] as const) {
      expect(decision(through("koyo_koyo", "app_status"), mode)).toBe("auto_approve");
    }
  });

  test("any of Koyo's runs without asking where the agent acts on its own, else agy asks", () => {
    const opening = through("koyo_koyo", "terminal_open");
    expect(decision(opening, "auto")).toBe("auto_approve");
    expect(decision(opening, "full_access")).toBe("auto_approve");
    expect(decision(opening, "ask")).toBe("allow");
    expect(decision(opening, "accept_edits")).toBe("allow");
    expect(decision(opening, null)).toBe("allow");
    expect(decision({ toolCall: { name: "mcp_koyo_koyo_tab_open" } }, "auto")).toBe("auto_approve");
  });

  test("a tool a chat is kept from is refused, and another server's is left to agy", () => {
    expect(decision(through("koyo_koyo", "worktree_delete"), "full_access")).toBe("deny");
    expect(decision(through("koyo", "terminal_open"), "auto")).toBe("allow");
    expect(decision({ toolCall: { name: "run_command" } }, "auto")).toBe("allow");
  });
});

describe("the mode an agy chat is in", () => {
  test("is what its title command last said, in Koyo's words", () => {
    const said = (cycle: string): unknown =>
      antigravityReport("title", { cycle_mode: cycle }, DEFAULT_CONFIG, null).mode;
    expect(said("auto")).toBe("auto");
    expect(said("accept-edits")).toBe("accept_edits");
    expect(said("default")).toBe("ask");
    expect(said("plan")).toBe("ask");
    expect(said("something new")).toBeUndefined();
  });
});

describe("a provider with no CLI of its own", () => {
  test("has none to start a chat in", () => {
    const gemini = new GeminiCliProvider({
      environment: async () => await Promise.resolve(ENV),
      onHost: false,
      harness: harnessAt("/usr/local/bin/gemini"),
      places: PLACES,
    });
    expect(gemini.cli).toBeUndefined();
  });
});

describe("the person's own title command", () => {
  const command = "jq -r .conversation_title";

  test("runs after Koyo's reporter, which passes it what agy gave", async () => {
    const env = home({ model: "gemini-4-neon", title: { type: "command", command } });
    const started = chat();
    await provider(DEFAULT_CONFIG, env).launch(started);
    const reporter = [KOYO, "cli-chat", "report", "antigravity", "title-passed", "--data-dir", DATA]
      .map((word) => `'${word}'`)
      .join(" ");
    expect(JSON.parse(readFileSync(join(started.files, "settings.json"), "utf8")))
      .toStrictEqual({ title: { type: "command", command: `${reporter} | ${command}` } });

    const payload = { conversation_title: "Koyo's", agent_state: "idle" };
    expect(antigravityReport("title-passed", payload, DEFAULT_CONFIG, null)).toEqual({
      state: "idle",
      beside: { subagents: 0, tasks: 0 },
      title: "Koyo's",
      output: JSON.stringify(payload),
    });
  });

  test("is none in settings that name another command, and the reporter titles the chat",
    async () => {
      const env = home({ statusLine: { type: "command", command: "true" } });
      const started = chat();
      await provider(DEFAULT_CONFIG, env).launch(started);
      const settings = readFileSync(join(started.files, "settings.json"), "utf8");
      expect(settings).toContain("'title' '--data-dir'");
      expect(settings).not.toContain("|");
    });
});

describe("what agy's title command says of a chat", () => {
  test("a turn at work, in its conversation, whose title it prints", () => {
    const payload = {
      conversation_id: CONVERSATION,
      conversation_title: "Fix the flaky test",
      agent_state: "tool_use",
      tool_confirmation_pending: false,
    };
    expect(antigravityReport("title", payload, DEFAULT_CONFIG, null)).toEqual({
      state: "working",
      beside: { subagents: 0, tasks: 0 },
      conversation: CONVERSATION,
      title: "Fix the flaky test",
      output: "Fix the flaky test",
    });
  });

  test("a tool that waits to be confirmed needs the person, whatever the state says", () => {
    const payload = { agent_state: "tool_use", tool_confirmation_pending: true };
    expect(antigravityReport("title", payload, DEFAULT_CONFIG, null))
      .toEqual({ state: "needs_you", beside: { subagents: 0, tasks: 0 }, output: "" });
  });

  test("it says how much it runs in the background beside its turn", () => {
    const left = { agent_state: "idle", task_count: 1 };
    expect(antigravityReport("title", left, DEFAULT_CONFIG, null))
      .toMatchObject({ state: "idle", beside: { subagents: 0, tasks: 1 } });
  });

  test("a session that's starting says nothing of a turn, nor of a conversation", () => {
    const starting = { conversation_id: "", agent_state: "initializing" };
    expect(antigravityReport("title", starting, DEFAULT_CONFIG, null)).toEqual({ output: "" });
    expect(antigravityReport("title", { agent_state: "idle" }, DEFAULT_CONFIG, null))
      .toEqual({ state: "idle", beside: { subagents: 0, tasks: 0 }, output: "" });
  });
});
