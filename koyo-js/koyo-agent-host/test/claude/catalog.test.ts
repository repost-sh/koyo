import type { ModelInfo } from "@anthropic-ai/claude-agent-sdk";
import { describe, expect, test } from "bun:test";

import { errorMessage } from "../../src/log";
import type { Catalog, Model } from "../../src/protocol/methods";
import { defaultModel, models } from "../../src/providers/claude/catalog";
import type { ClaudeDeps } from "../../src/providers/claude/provider";
import { DEFAULT_CONFIG } from "../../src/providers/provider";
import type { Env } from "../../src/providers/shared/environment";
import { ENV, FakeQuery, provider } from "./support";

/** The folders of two setups' worktrees, each in a container on a server. */
const SHOP = "/var/lib/koyo/work/shop-environment";
const REPO = "/var/lib/koyo/work/repo-environment";

/**
 * Starts a CLI anywhere but in those folders, whose containers are still being made: there it
 * exits as Incus does for a container that doesn't run.
 */
const unmade: ClaudeDeps["start"] = (params) => {
  if (params.options.cwd === SHOP || params.options.cwd === REPO) {
    throw new Error("Claude Code process exited with code 125");
  }
  return new FakeQuery(params);
};

describe("the catalog", () => {
  test("has the CLI's models, the folder's commands, and its settings' default mode", async () => {
    const { claude } = provider();
    expect(await claude.catalog("/work/a")).toEqual({
      models: [{
        id: "default",
        name: "Default",
        label: "Default",
        runs: null,
        efforts: ["low", "medium", "high"],
        fast: true,
        auto: true,
      }],
      commands: [{ name: "compact", description: "Compact the conversation", argumentHint: null }],
      defaultMode: "accept_edits",
      defaultModel: null,
    });
  });

  test("says the model Claude's settings run, the environment's ahead of `model`", async () => {
    const settings = { mode: "acceptEdits", model: "opus" } as const;
    const inEnv = async (): Promise<Env> =>
      await Promise.resolve({ ...ENV, ANTHROPIC_MODEL: "sonnet" });
    const catalog = async (deps: Partial<ClaudeDeps>): Promise<Catalog> =>
      await provider(deps).claude.catalog("/w");
    const named = await catalog({ settings: async () => await Promise.resolve(settings) });
    expect(named.defaultModel).toBe("opus");
    const fromLogin = await catalog({
      environment: inEnv,
      settings: async () => await Promise.resolve(settings),
    });
    expect(fromLogin.defaultModel).toBe("sonnet");
    const fromSettings = await catalog({
      environment: inEnv,
      settings: async () => await Promise.resolve({ ...settings, envModel: "haiku" }),
    });
    expect(fromSettings.defaultModel).toBe("haiku");
  });

  test("names a listed model for the default, else what the settings say", () => {
    const row = (id: string, runs: string | null): Model =>
      ({ id, name: id, label: id, runs, efforts: [], fast: false, auto: false });
    const listed = [row("default", "claude-fable-5-1"), row("opus", "claude-opus-5-5")];
    expect(defaultModel(undefined, listed)).toBeNull();
    expect(defaultModel("", listed)).toBeNull();
    expect(defaultModel("opus", listed)).toBe("opus");
    expect(defaultModel("claude-opus-5-5", listed)).toBe("opus");
    expect(defaultModel("claude-fable-5-1", listed)).toBe("default");
    expect(defaultModel("claude-mystery", listed)).toBe("claude-mystery");
    const both = [row("default", "claude-opus-5-5"), row("opus", "claude-opus-5-5")];
    expect(defaultModel("claude-opus-5-5", both)).toBe("opus");
  });

  test("has the Default row go by the name of what it runs", () => {
    const opus = { value: "opus", displayName: "Opus 5.5", description: "", resolvedModel: "o-5" };
    const row = { value: "default", displayName: "Default (recommended)", description: "" };
    const labels = (list: ModelInfo[]): string[] => models(list).map((model) => model.label);

    expect(labels([{ ...row, resolvedModel: "o-5" }, opus])).toEqual(["Opus 5.5", "Opus 5.5"]);
    expect(labels([{ ...row, resolvedModel: "other" }, opus]))
      .toEqual(["other", "Opus 5.5"]);
    expect(labels([row, opus])).toEqual(["Default (recommended)", "Opus 5.5"]);
  });

  test("reports Claude's own default mode, whatever Koyo's settings name", async () => {
    const { claude } = provider();
    claude.setConfig({ ...DEFAULT_CONFIG, defaultMode: "auto" });
    expect((await claude.catalog("/work/a")).defaultMode).toBe("accept_edits");
  });

  test("runs Claude in no chat's folder for the models alone, but in the host's own", async () => {
    const { claude, queries } = provider();
    expect((await claude.catalog(SHOP, false)).models).toHaveLength(1);
    expect(queries.map((query) => query.options.cwd)).toEqual([process.cwd()]);
  });

  test("keeps what the CLI said while and after a probe in a container being made fails",
    async () => {
      const folders: (string | undefined)[] = [];
      const { claude } = provider({
        start: (params) => {
          folders.push(params.options.cwd);
          return unmade(params);
        },
      });
      await claude.status(false);
      const failing = claude.catalog(SHOP);
      expect((await claude.catalog(REPO, false)).models).toHaveLength(1);
      expect(await failing.then(() => "answered", errorMessage))
        .toBe("Claude Code process exited with code 125");
      expect((await claude.catalog(REPO, false)).models).toHaveLength(1);
      expect(folders).toEqual([process.cwd(), SHOP]);
    });

  test("starts no probe in a new folder for its models alone", async () => {
    const { claude, queries } = provider();
    await claude.catalog("/work/a");
    expect(await claude.catalog("/work/b", false)).toMatchObject({ commands: [] });
    expect(queries).toHaveLength(1);
  });

  test("shares a probe already running for the folder", async () => {
    const { claude, queries } = provider();
    const both = [claude.catalog("/work/a"), claude.catalog("/work/a")];
    await Promise.all(both);
    expect(queries).toHaveLength(1);
  });

  test("probes a folder again once the probe before it settled", async () => {
    const { claude, queries } = provider();
    await claude.status(true);
    await claude.status(true);
    expect(queries).toHaveLength(2);
  });
});
