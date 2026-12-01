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
    find: () => AGY,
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
      command: [AGY, "--settings", join(files, "settings.json")],
      setup: "needed",
      instructions: null,
    });
  });
});

describe("setting Koyo up in agy", () => {
  const config: Config = { ...DEFAULT_CONFIG, koyoTools: KOYO };
  const koyo = { program: KOYO, dataDir: DATA };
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
    const hooks = z.object({ koyo: z.object({ SessionStart: z.array(z.unknown()) }) })
      .parse(read(folder, "hooks.json"));
    const hook = z.object({ type: z.literal("command"), command: z.string(), timeout: z.number() })
      .parse(hooks.koyo.SessionStart[0]);
    const ran = (env: Record<string, string>): string =>
      spawnSync("/bin/sh", ["-c", hook.command.replaceAll(KOYO, "/bin/echo")], { env })
        .stdout.toString().trim();
    expect(ran({})).toBe("{}");
    expect(ran({ KOYO_CLI_CHAT: "0192" }))
      .toBe(`cli-chat report antigravity SessionStart --data-dir ${DATA}`);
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
    await cli.setup?.(true, { program: "/old/koyo", dataDir: "/old/data" }, scratch());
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
    expect(antigravityReport("SessionStart", payload, config)).toEqual({
      conversation: CONVERSATION,
      output: JSON.stringify({ injectSteps: [{ systemMessage: { systemMessage: words } }] }),
    });
  });

  test("nothing to add with Koyo's instructions off, or with no tools of Koyo's", () => {
    const off: Config = { ...DEFAULT_CONFIG, koyoTools: KOYO, instructions: false };
    for (const config of [off, DEFAULT_CONFIG]) {
      expect(antigravityReport("SessionStart", payload, config))
        .toEqual({ conversation: CONVERSATION, output: "{}" });
    }
  });
});

describe("Koyo's tools in an agy chat", () => {
  const Settings = z.object({
    permissions: z.object({ allow: z.array(z.string()), deny: z.array(z.string()).optional() }),
  });

  test("the ones that only read run without asking, beside the person's own rules", async () => {
    const env = home({ permissions: { allow: ["command(git)"], deny: ["command(sudo)"] } });
    const started = chat();
    await provider({ ...DEFAULT_CONFIG, koyoTools: KOYO }, env).launch(started);
    const { permissions } = Settings
      .parse(JSON.parse(readFileSync(join(started.files, "settings.json"), "utf8")));
    expect(permissions.deny).toStrictEqual([
      "command(sudo)",
      "mcp(koyo_koyo/worktree_delete)",
      "mcp(koyo_koyo/app_launch)",
    ]);
    expect(permissions.allow.slice(0, 2))
      .toStrictEqual(["command(git)", "mcp(koyo_koyo/app_status)"]);
    expect(permissions.allow).not.toContain("mcp(koyo_koyo/terminal_send)");
  });
});

describe("the person's own agy settings", () => {
  test("a part that can't be read is none, and the other stands", async () => {
    const env = home({ title: { type: "command", command: "true" }, permissions: null });
    const started = chat();
    await provider({ ...DEFAULT_CONFIG, koyoTools: KOYO }, env).launch(started);
    const settings = readFileSync(join(started.files, "settings.json"), "utf8");
    expect(settings).toContain("'title-passed'");
    expect(settings).toContain("mcp(koyo_koyo/app_status)");
  });
});

describe("a provider with no CLI of its own", () => {
  test("has none to start a chat in", () => {
    const gemini = new GeminiCliProvider({
      environment: async () => await Promise.resolve(ENV),
      find: () => "/usr/local/bin/gemini",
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
    expect(antigravityReport("title-passed", payload, DEFAULT_CONFIG)).toEqual({
      state: "idle",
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
    expect(antigravityReport("title", payload, DEFAULT_CONFIG)).toEqual({
      state: "working",
      conversation: CONVERSATION,
      title: "Fix the flaky test",
      output: "Fix the flaky test",
    });
  });

  test("a tool that waits to be confirmed needs the person, whatever the state says", () => {
    const payload = { agent_state: "tool_use", tool_confirmation_pending: true };
    expect(antigravityReport("title", payload, DEFAULT_CONFIG))
      .toEqual({ state: "needs_you", output: "" });
  });

  test("a session that's starting says nothing of a turn, nor of a conversation", () => {
    const starting = { conversation_id: "", agent_state: "initializing" };
    expect(antigravityReport("title", starting, DEFAULT_CONFIG)).toEqual({ output: "" });
    expect(antigravityReport("title", { agent_state: "idle" }, DEFAULT_CONFIG))
      .toEqual({ state: "idle", output: "" });
  });
});
