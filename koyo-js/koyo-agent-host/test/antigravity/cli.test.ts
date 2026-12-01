import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { afterEach, describe, expect, test } from "bun:test";

import { antigravityReport } from "../../src/providers/antigravity/cli";
import { AntigravityProvider } from "../../src/providers/antigravity/provider";
import type { ProviderCli } from "../../src/providers/cli";
import { GeminiCliProvider } from "../../src/providers/gemini/provider";
import { type Config, DEFAULT_CONFIG } from "../../src/providers/provider";
import type { Env } from "../../src/providers/shared/environment";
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

/** The CLI of a provider told `config`, which runs in `env`. */
function provider(config: Config = DEFAULT_CONFIG, env: Env = ENV): ProviderCli {
  const antigravity = new AntigravityProvider({
    environment: async () => await Promise.resolve(env),
    find: () => AGY,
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

  test("its settings show the command of a new chat, and no instructions of Koyo's", async () => {
    const files = scratch();
    expect(await provider({ ...DEFAULT_CONFIG, koyoTools: KOYO }).status(files)).toStrictEqual({
      command: [AGY, "--settings", join(files, "settings.json")],
      tools: false,
      instructions: null,
    });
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
    expect(antigravityReport("title-passed", payload)).toEqual({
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
    expect(antigravityReport("title", payload)).toEqual({
      state: "working",
      conversation: CONVERSATION,
      title: "Fix the flaky test",
      output: "Fix the flaky test",
    });
  });

  test("a tool that waits to be confirmed needs the person, whatever the state says", () => {
    const payload = { agent_state: "tool_use", tool_confirmation_pending: true };
    expect(antigravityReport("title", payload)).toEqual({ state: "needs_you", output: "" });
  });

  test("a session that's starting says nothing of a turn, nor of a conversation", () => {
    const starting = { conversation_id: "", agent_state: "initializing" };
    expect(antigravityReport("title", starting)).toEqual({ output: "" });
    expect(antigravityReport("title", { agent_state: "idle" }))
      .toEqual({ state: "idle", output: "" });
  });
});
