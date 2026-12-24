import { readFileSync } from "node:fs";
import { join } from "node:path";

import { afterEach, describe, expect, test } from "bun:test";

import type { Launch } from "../../src/protocol/cli";
import { HostError } from "../../src/protocol/errors";
import { cliConfig } from "../../src/providers/cli";
import { FakeProvider } from "../../src/providers/fake";
import { CONFIG_ENV, opencodeReport } from "../../src/providers/opencode/cli";
import {
  OPENCODE_INSTALL,
  type OpencodeDeps,
  OpencodeProvider,
} from "../../src/providers/opencode/provider";
import { type Config, DEFAULT_CONFIG } from "../../src/providers/provider";
import { KOYO_TOOLS_PROMPT } from "../../src/providers/shared/prompts";
import { Store } from "../../src/store/store";
import { Pictures } from "../../src/threads/renditions";
import { Threads } from "../../src/threads/threads";
import { cliChat as chat, DATA, KOYO, koyoSettings, ready } from "../support/cli";
import { harnessAt, nowhere } from "../support/harness";
import { PLACES } from "../support/places";
import { ENV } from "../support/provider";
import { CREATE } from "../support/records";
import { removeScratch, scratch } from "../support/scratch";

afterEach(removeScratch);

const OPENCODE = "/opt/homebrew/bin/opencode";
const SESSION = "ses_237e1a666001YioUvVM47PD0D2";

const settings = koyoSettings;

/** A provider told `config`, with opencode where `find` says. */
function provider(config: Config, deps: Partial<OpencodeDeps> = {}): OpencodeProvider {
  const opencode = new OpencodeProvider({
    environment: async () => await Promise.resolve(ENV),
    onHost: false,
    harness: harnessAt(OPENCODE, "2.4.3"),
    ...deps,
  });
  opencode.setConfig(config);
  return opencode;
}

/** The configuration a launch gives opencode. */
function configOf(launch: Launch): unknown {
  const text = ready(launch).env[CONFIG_ENV];
  if (text === undefined) {
    throw new Error("No configuration is given.");
  }
  return JSON.parse(text);
}

/** What a CLI's settings are while the person set nothing. */
const AS_IT_COMES = cliConfig(DEFAULT_CONFIG, "opencode");

describe("OpenCode's status", () => {
  test("has no chat view: its chats run in its own CLI only", () => {
    expect(provider(settings()).chatView).toBeNull();
  });

  test("is ready where opencode is, with its version", async () => {
    expect(await provider(settings()).status(false)).toMatchObject({
      provider: "opencode",
      name: "OpenCode",
      state: "ready",
      executable: OPENCODE,
      version: "2.4.3",
      installCommand: "brew install opencode",
    });
  });

  test("is missing, and runs no chat, where there's no opencode", async () => {
    const opencode = provider(settings(), { harness: nowhere });
    expect(await opencode.status(false)).toMatchObject({
      state: "missing",
      executable: null,
      installCommand: OPENCODE_INSTALL,
    });
    expect(await opencode.cli.status(scratch())).toBeNull();
    expect(await opencode.cli.launch(chat())).toStrictEqual({
      state: "refused",
      message: "OpenCode isn't installed. Install it, then open the chat again.",
    });
  });

  test("on a host is missing, and refuses a chat, in words that say Koyo puts it there",
    async () => {
      const opencode = provider(settings(), { onHost: true, harness: nowhere });
      expect(await opencode.status(false)).toMatchObject({
        state: "missing",
        message: "Koyo puts OpenCode here itself, at the version on the Mac this host was added "
          + "from.",
      });
      expect(await opencode.cli.launch(chat())).toStrictEqual({
        state: "refused",
        message: "OpenCode isn't installed. Koyo puts it here itself, at the version on the Mac "
          + "this host was added from: open the chat again once it's here.",
      });
    });

  test("says its chats start a server of their own, the person's arguments after", async () => {
    const config = settings({
      cli: { opencode: { ...AS_IT_COMES, arguments: ["--auto"] } },
    });
    expect(await provider(config).cli.status(scratch())).toStrictEqual({
      program: OPENCODE,
      adds: ["--standalone"],
      arguments: ["--auto"],
      setup: null,
      instructions: KOYO_TOOLS_PROMPT,
      takesChoices: false,
    });
  });

  test("adds no instructions while Koyo's tools are off", async () => {
    const status = await provider(settings({ koyoTools: null })).cli.status(scratch());
    expect(status?.instructions).toBeNull();
  });
});

describe("starting OpenCode as a chat", () => {
  test("starts a new conversation under a Koyo id, asking what the person asked", async () => {
    const config = settings({ cli: { opencode: { ...AS_IT_COMES, arguments: ["--auto"] } } });
    const launch = ready(await provider(config).cli.launch(chat({ ask: "Fix the build" })));
    expect(launch.program).toBe(OPENCODE);
    const [standalone, session, id, ...rest] = launch.args;
    expect([standalone, session]).toStrictEqual(["--standalone", "--session"]);
    expect(id).toMatch(/^ses_[0-9a-f]{32}$/u);
    expect(rest).toStrictEqual(["--prompt", "Fix the build", "--auto"]);
  });

  test("goes on in the chat's conversation, asking nothing", async () => {
    const launch = await provider(settings()).cli.launch(chat({ conversation: SESSION }));
    expect(ready(launch).args).toStrictEqual(["--standalone", "--session", SESSION]);
  });

  test("gives it Koyo's plugin, tools and instructions, and writes their files", async () => {
    const files = scratch();
    const launch = await provider(settings()).cli.launch(chat({ files }));
    expect(configOf(launch)).toMatchObject({
      plugins: [{
        package: join(files, "plugin"),
        options: { program: KOYO, dataDir: DATA },
      }],
      instructions: [join(files, "instructions.md")],
      mcp: {
        servers: {
          koyo: {
            type: "local",
            command: [KOYO, "mcp"],
            environment: { KOYO_DATA_DIR: DATA },
          },
        },
      },
      permission: { koyo_app_status: "allow", koyo_worktree_delete: "deny" },
    });
    expect(readFileSync(join(files, "instructions.md"), "utf8")).toBe(`${KOYO_TOOLS_PROMPT}\n`);
    const plugin = readFileSync(join(files, "plugin", "server.js"), "utf8");
    expect(plugin).toContain("\"cli-chat\", \"report\", \"opencode\"");
    expect(plugin).toContain("session.execution.started");
    expect(plugin).toContain("form.created");
  });

  test("gives it the plugin alone while Koyo's tools are off", async () => {
    const files = scratch();
    const launch = await provider(settings({ koyoTools: null })).cli.launch(chat({ files }));
    expect(configOf(launch)).toStrictEqual({
      plugins: [{ package: join(files, "plugin"), options: { program: KOYO, dataDir: DATA } }],
    });
  });

  test("joins Koyo's configuration to the person's own, their permissions winning", async () => {
    const theirs = JSON.stringify({
      model: "tinker/inkling-mini",
      plugins: ["opencode-wakatime"],
      permission: { koyo_app_status: "ask", bash: "ask" },
      mcp: { servers: { docs: { type: "remote", url: "https://docs.example.com/mcp" } } },
    });
    const environment = { OPENCODE_CONFIG_CONTENT: theirs };
    const config = settings({ cli: { opencode: { ...AS_IT_COMES, environment } } });
    const files = scratch();
    const given = configOf(await provider(config).cli.launch(chat({ files })));
    expect(given).toMatchObject({
      model: "tinker/inkling-mini",
      plugins: ["opencode-wakatime", { package: join(files, "plugin") }],
      permission: { koyo_app_status: "ask", bash: "ask", koyo_tab_list: "allow" },
      mcp: { servers: { docs: { type: "remote" }, koyo: { type: "local" } } },
    });
  });

  test("starts nothing on configuration of the person's it can't read", async () => {
    const environment = { OPENCODE_CONFIG_CONTENT: "{ not json" };
    const config = settings({ cli: { opencode: { ...AS_IT_COMES, environment } } });
    const launch = await provider(config).cli.launch(chat());
    expect(launch.state).toBe("refused");
  });
});

describe("what OpenCode's plugin reports", () => {
  test("a prompt of the person's says the conversation, at work", () => {
    expect(opencodeReport("prompt", { session: SESSION })).toStrictEqual({
      conversation: SESSION,
      state: "working",
      output: "",
    });
  });

  test("a turn's end says how its last reply opens, and the subagents still at work", () => {
    const said = "## Fixed\n\nThe build passes now.";
    expect(opencodeReport("idle", { said, subagents: 1 })).toStrictEqual({
      state: "idle",
      said: "Fixed",
      beside: { subagents: 1, tasks: 0 },
      output: "",
    });
  });

  test("a turn without a reply says nothing of what it said", () => {
    expect(opencodeReport("idle", { said: null, subagents: 0 })).toStrictEqual({
      state: "idle",
      said: undefined,
      beside: { subagents: 0, tasks: 0 },
      output: "",
    });
  });

  test("a permission asked waits on the person, and its reply goes back to work", () => {
    expect(opencodeReport("needs_you", {})).toStrictEqual({ state: "needs_you", output: "" });
    expect(opencodeReport("working", { subagents: 0 })).toStrictEqual({
      state: "working",
      beside: { subagents: 0, tasks: 0 },
      output: "",
    });
  });

  test("a subagent's start or end counts the subagents, and a rename titles the chat", () => {
    expect(opencodeReport("subagents", { subagents: 2 })).toStrictEqual({
      beside: { subagents: 2, tasks: 0 },
      output: "",
    });
    expect(opencodeReport("title", { title: "Fix the build" })).toStrictEqual({
      title: "Fix the build",
      output: "",
    });
  });

  test("anything else says nothing", () => {
    expect(opencodeReport("session.step.started", {})).toStrictEqual({ output: "" });
    expect(opencodeReport("idle", "not an object")).toMatchObject({ state: "idle" });
  });
});

describe("a provider whose chats run in its own CLI only", () => {
  function threads(): Threads {
    return new Threads({
      store: Store.open(":memory:"),
      providers: [new FakeProvider(), provider(settings())],
      attachments: scratch(),
      pictures: Pictures.open(scratch(), scratch()),
      koyo: "/Applications/Koyo.app/Contents/MacOS/koyo",
      machine: "/not/here/machine.json",
      readings: "/not/here/readings.json",
      places: PLACES,
      now: () => new Date().toISOString(),
    });
  }

  test("has no chat in Koyo's chat view, nor a catalog for one", () => {
    const refused = threads();
    expect(() => refused.hosted("opencode")).toThrow(HostError);
    expect(() => refused.create({ ...CREATE, provider: "opencode" })).toThrow(
      "`opencode` runs its chats in its own CLI only, in one of Koyo's terminals.",
    );
    expect(refused.create(CREATE).provider).toBe("fake");
  });
});
