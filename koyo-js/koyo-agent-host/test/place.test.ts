import { randomUUID } from "node:crypto";
import {
  chmodSync, existsSync, mkdirSync, readdirSync, readFileSync, utimesSync, writeFileSync,
} from "node:fs";
import { join } from "node:path";

import type { Options, SpawnedProcess } from "@anthropic-ai/claude-agent-sdk";
import { afterEach, describe, expect, test } from "bun:test";

import { claudeHome, realPathHere } from "../src/place/here";
import { hasTurns, messageIds, projectName } from "../src/place/transcripts";
import { Preferences } from "../src/protocol/methods";
import { openTransport } from "../src/providers/acp/handshake";
import { koyoMcpServers } from "../src/providers/acp/provider";
import { ClaudeProvider } from "../src/providers/claude/provider";
import { reporter } from "../src/providers/cli";
import type { SessionSpec } from "../src/providers/provider";
import type { Given } from "../src/providers/shared/given";
import { ENV, FakeQuery, Sink, spec } from "./claude/support";
import { prompt } from "./support/actor";
import { chat, closeChats, said, stored } from "./support/chat";
import { cliChat, cliOf, KOYO, koyoSettings, ready } from "./support/cli";
import { harnessGiven } from "./support/harness";
import { PLACES } from "./support/places";
import { removeScratch, scratch } from "./support/scratch";
import { checkout, type Server, server, siteOf } from "./support/server";
import { until } from "./support/wait";

const TOKEN = "sk-ant-oat01-the-account-in-use";
const GIVEN: Given = { vars: { CLAUDE_CODE_OAUTH_TOKEN: TOKEN }, account: "ana@example.com" };
const SESSION = "6d1f0c2a-35b7-4c9e-8f0a-2b1c3d4e5f60";
const HERE_KOYO = "/Applications/Koyo.app/Contents/MacOS/koyo";

const configDir = process.env["CLAUDE_CONFIG_DIR"];
afterEach(() => {
  if (configDir === undefined) {
    delete process.env["CLAUDE_CONFIG_DIR"];
  } else {
    process.env["CLAUDE_CONFIG_DIR"] = configDir;
  }
  closeChats();
  removeScratch();
});

/** A program, on the server and shared into every container, that does nothing. */
function program(): string {
  const path = join(scratch(), "claude");
  writeFileSync(path, "#!/bin/sh\nexit 0\n");
  chmodSync(path, 0o755);
  return path;
}

/** Claude, on fake queries, on `on`, run from `executable` with what `GIVEN` gives. */
interface OnServer {
  readonly claude: ClaudeProvider;
  readonly queries: FakeQuery[];
}

function claudeOn(on: Server, executable: string): OnServer {
  const queries: FakeQuery[] = [];
  const claude = new ClaudeProvider({
    environment: async () => await Promise.resolve(ENV),
    given: () => GIVEN,
    onHost: false,
    start: (params) => {
      const query = new FakeQuery(params);
      queries.push(query);
      return query;
    },
    harness: harnessGiven(executable, "2.1.317", () => GIVEN),
    settings: async () => await Promise.resolve({}),
    resumable: async () => await Promise.resolve(false),
    places: on.places,
    stopMs: 50,
  });
  return { claude, queries };
}

/** The options Claude's chat view opens a session of `opened` with, on `on`. */
async function optionsOf(on: Server, opened: SessionSpec): Promise<Options | undefined> {
  const { claude, queries } = claudeOn(on, program());
  const session = claude.open(opened, new Sink());
  expect(await until(() => queries.length > 0, 2000)).toBe(true);
  await session.close();
  return queries[0]?.options;
}

/**
 * The door of `on`'s container `name`, as a path in it: the host's own socket's path on a
 * server, else its own in the doors' folder (`Layout::door`).
 */
function doorOf(on: Server, name: string): string {
  return on.doors === null ? join(on.data, "agents", "host.sock") : join(on.doors, `${name}.sock`);
}

async function exited(child: SpawnedProcess): Promise<void> {
  const done = Promise.withResolvers<undefined>();
  child.once("exit", () => {
    done.resolve(undefined);
  });
  if (child.exitCode !== null || child.signalCode !== null) {
    done.resolve(undefined);
  }
  await done.promise;
}

describe("a chat in a container", () => {
  test("starts Claude through `koyo container exec`, which is handed what Claude is given in "
    + "a file it takes, never as its own environment nor its arguments, and nothing of the "
    + "server's login", async () => {
    const on = server(() => GIVEN);
    const cwd = checkout(on, "ledger-fix");
    const executable = program();
    const { claude, queries } = claudeOn(on, executable);
    const session = claude.open(spec({ cwd }), new Sink());
    expect(await until(() => queries.length > 0, 2000)).toBe(true);
    const options = queries[0]?.options;
    const spawn = options?.spawnClaudeCodeProcess;
    if (options?.env === undefined || spawn === undefined) {
      throw new Error("The session's options name an environment and a spawn.");
    }
    expect(options.env).toStrictEqual({
      ...GIVEN.vars,
      DISABLE_AUTOUPDATER: "1",
      CLAUDE_CONFIG_DIR: on.claudeHome,
      CLAUDE_CODE_SYNC_PLUGIN_INSTALL: "1",
    });

    const args = ["--output-format", "stream-json", "--verbose"];
    const env = { ...options.env, CLAUDE_CODE_ENTRYPOINT: "sdk-ts" };
    const signal = new AbortController().signal;
    await exited(spawn({ command: executable, args, cwd, env, signal }));
    await session.close();

    const [run, ...more] = on.runs();
    expect(more).toHaveLength(0);
    const helper = ["container", "exec", ...siteOf(on), "--environment", "<given>", "--cwd", cwd,
      "--"];
    expect(run?.argv).toStrictEqual([...helper, executable, ...args]);
    expect(run?.given).toStrictEqual(env);
    expect(Object.values(run?.env ?? {})).not.toContain(TOKEN);
    expect(run?.argv.join("\n")).not.toContain(TOKEN);
    expect(readdirSync(on.folder)).toStrictEqual([]);
  });

  test("starts an ACP agent through `koyo container exec` likewise", async () => {
    const on = server(() => GIVEN);
    const cwd = checkout(on, "ledger-fix");
    const executable = program();
    const launch = { command: executable, args: ["--acp"], env: { GEMINI_API_KEY: TOKEN } };
    const transport = openTransport(launch, on.places.of(cwd), cwd, "Gemini CLI");
    expect((await transport.exited).code).toBe(0);
    const [run] = on.runs();
    const helper = ["container", "exec", ...siteOf(on), "--environment", "<given>", "--cwd", cwd,
      "--"];
    expect(run?.argv).toStrictEqual([...helper, executable, "--acp"]);
    expect(run?.given).toStrictEqual({ GEMINI_API_KEY: TOKEN });
    expect(run?.env).not.toHaveProperty("GEMINI_API_KEY");
    expect(run?.argv.join("\n")).not.toContain(TOKEN);
    expect(readdirSync(on.folder)).toStrictEqual([]);
  });

  test("has Koyo's tools as `koyo mcp --in-container --door <door>`, in Koyo's chat view and for "
    + "an ACP agent, where one here keeps `koyo mcp`: its door the host's own socket's path on a "
    + "server, its own in the doors' folder beside", async () => {
    const preferences = Preferences.parse({ koyoTools: true });
    for (const on of [server(() => GIVEN), server(() => GIVEN, true)]) {
      const inContainer = ["mcp", "--in-container", "--door", doorOf(on, "ledger-fix")];
      const chats = [
        { folder: checkout(on, "ledger-fix"), args: inContainer },
        { folder: scratch(), args: ["mcp"] },
      ];
      for (const { folder, args } of chats) {
        const viewed = chat(folder, {}, on.places);
        viewed.threads.setPreferences(preferences);
        viewed.threads.actor(viewed.thread.id).send(prompt("Find the flaky test."), "auto");
        const opened = viewed.provider.session.spec;
        const koyoTools = { command: HERE_KOYO, args };
        expect(opened.koyoTools).toStrictEqual(koyoTools);
        const env = { KOYO_CHAT: viewed.thread.id };
        expect((await optionsOf(on, opened))?.mcpServers?.["koyo"])
          .toStrictEqual({ type: "stdio", ...koyoTools, env });
        expect(koyoMcpServers(opened)).toStrictEqual([
          { name: "koyo", ...koyoTools, env: [{ name: "KOYO_CHAT", value: viewed.thread.id }] },
        ]);
      }
    }
  });

  test("keeps the files its Claude CLI starts with in a folder of the container's own, which "
    + "its arguments name, Koyo's tools' among them, their server `koyo mcp --in-container`",
  async () => {
    const on = server(() => GIVEN, true);
    const cwd = checkout(on, "ledger-fix");
    const { claude } = claudeOn(on, program());
    claude.setConfig(koyoSettings());
    const files = join(on.data, "agents", "cli", "claude");
    const koyo = { program: KOYO, dataDir: on.data };
    const launch = ready(await cliOf(claude).launch(cliChat({ cwd, files, koyo })));

    const own = join(on.home, ".koyo", "chats", "claude");
    const plugin = join(own, "plugin");
    const [mcp, instructions] = [join(own, "mcp.json"), join(own, "instructions.md")];
    expect(launch.args).toContain(`--mcp-config=${mcp}`);
    expect(launch.args[launch.args.indexOf("--append-system-prompt-file") + 1]).toBe(instructions);
    expect(launch.args[launch.args.indexOf("--plugin-dir") + 1]).toBe(plugin);
    expect(launch.env).toStrictEqual({
      ...GIVEN.vars,
      DISABLE_AUTOUPDATER: "1",
      CLAUDE_CONFIG_DIR: on.claudeHome,
    });
    const kept = [
      mcp,
      instructions,
      join(plugin, ".claude-plugin", "plugin.json"),
      join(plugin, "hooks", "hooks.json"),
    ];
    const written = on.runs().filter(({ argv }) => argv.includes("--plain"));
    const order = (a: string, b: string): number => a.localeCompare(b);
    const paths = written.map(({ argv }) => argv.at(-1) ?? "");
    expect(paths.toSorted(order)).toStrictEqual(kept.toSorted(order));
    const hooks: unknown = JSON.parse(readFileSync(join(plugin, "hooks", "hooks.json"), "utf8"));
    expect(hooks).toMatchObject({
      hooks: { Stop: [{ hooks: [{ command: reporter(koyo, "claude", "Stop") }] }] },
    });
    const args = ["mcp", "--in-container", "--door", doorOf(on, "ledger-fix")];
    expect(JSON.parse(readFileSync(mcp, "utf8"))).toStrictEqual({
      mcpServers: { koyo: { type: "stdio", command: KOYO, args, env: { KOYO_DATA_DIR: on.data } } },
    });
    expect(existsSync(files)).toBe(false);
  });
});

/** A line of a transcript, as Claude Code writes one. */
function entry(uuid: string, parent: string | null, type: "user" | "assistant"): string {
  const content = type === "user"
    ? "Where is the ledger's rounding?"
    : [{ type: "text", text: "In src/ledger/settle.ts, line 42." }];
  return JSON.stringify({
    parentUuid: parent,
    isSidechain: false,
    type,
    message: { role: type, content },
    uuid,
    timestamp: "2026-12-07T10:00:00.000Z",
    sessionId: SESSION,
    cwd: "/where/it/started",
  });
}

/** Puts `bytes` as the transcript of `SESSION` in `home`, Claude's folder, of folder `cwd`. */
function transcript(home: string, cwd: string, bytes: string): void {
  const folder = join(home, "projects", projectName(realPathHere(cwd)));
  mkdirSync(folder, { recursive: true });
  writeFileSync(join(folder, `${SESSION}.jsonl`), bytes);
}

test("a container's place reads the conversation of a transcript as this machine's reads the "
  + "same bytes", async () => {
  process.env["CLAUDE_CONFIG_DIR"] = join(scratch(), "claude");
  const on = server(() => GIVEN);
  const there = checkout(on, "ledger-fix");
  const here = join(scratch(), "ledger");
  mkdirSync(here);
  const [asked, first, again, next] = [randomUUID(), randomUUID(), randomUUID(), randomUUID()];
  const bytes = [
    entry(asked, null, "user"),
    entry(first, asked, "assistant"),
    entry(again, asked, "assistant"),
    entry(next, again, "user"),
    "{ a torn line",
    "",
  ].join("\n");
  transcript(claudeHome(), here, bytes);
  transcript(on.claudeHome, there, bytes);

  const mine = PLACES.of(here);
  const theirs = on.places.of(there);
  expect(await messageIds(mine, SESSION)).toStrictEqual([asked, again, next]);
  expect(await theirs.conversation(SESSION)).toStrictEqual(await mine.conversation(SESSION));
  const opening = await mine.conversation(SESSION, 1);
  expect(opening).toHaveLength(1);
  expect(await theirs.conversation(SESSION, 1)).toStrictEqual(opening);
  expect(await hasTurns(theirs, SESSION)).toBe(true);
  expect(await hasTurns(theirs, randomUUID())).toBe(false);
  expect(on.runs().every(({ argv }) => argv.includes("--plain"))).toBe(true);
});

test("going back checks a container checkout's files through its place, to the millisecond",
  async () => {
    const on = server(() => GIVEN);
    const cwd = checkout(on, "ledger-fix");
    const viewed = chat(cwd, {}, on.places);
    const run = await said(viewed, "First");
    const settled = Date.parse(stored(viewed).filesSettledAt ?? "");
    const written = (name: string, atMs: number): string => {
      const path = join(cwd, name);
      writeFileSync(path, "words");
      utimesSync(path, new Date(atMs), new Date(atMs));
      return path;
    };
    const files = [written("a.txt", settled - 400), written("b.txt", settled + 400)];
    viewed.provider.changes = {
      files: [...files, join(cwd, "gone.txt")],
      insertions: 1,
      deletions: 1,
    };
    const back = await viewed.threads.filesBack(viewed.thread.id, run);
    expect(back).toMatchObject({
      files: ["a.txt", "b.txt", "gone.txt"],
      blocked: "b.txt changed since this chat last worked on it.",
    });
    const asked = on.runs().map(({ argv }) => argv);
    expect(asked).toHaveLength(1);
    expect(asked[0]?.slice(0, 13)).toStrictEqual(
      ["container", "exec", ...siteOf(on), "--plain", "--cwd", cwd, "--", "/bin/sh"],
    );
    expect(asked[0]?.slice(-3)).toStrictEqual(["a.txt", "b.txt", "gone.txt"]);
  });
