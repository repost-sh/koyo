import { randomUUID } from "node:crypto";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { getSessionMessages, type RewindFilesResult } from "@anthropic-ai/claude-agent-sdk";
import { afterEach, describe, expect, test } from "bun:test";

import { reportHere } from "../../src/host";
import { HostError } from "../../src/protocol/errors";
import { CLAUDE_INSTALL, CLAUDE_NAME, CLAUDE_SIGN_IN } from "../../src/providers/claude/catalog";
import type { ClaudeDeps, ClaudeProvider } from "../../src/providers/claude/provider";
import { type Given, NOTHING } from "../../src/providers/shared/given";
import { failed, success } from "../fixtures/claude/frames";
import { harnessGiven, nowhere } from "../support/harness";
import { PLACES } from "../support/places";
import { turnOf } from "../support/provider";
import { removeScratch, scratch } from "../support/scratch";
import { settle, until } from "../support/wait";
import { FakeQuery, INITIALIZED, provider, Sink, spec } from "./support";

afterEach(removeScratch);

describe("Claude's status", () => {
  test("is ready, with the account, once the CLI answers its probe", async () => {
    const { claude, queries } = provider();
    expect(await claude.status(false)).toEqual({
      provider: "claude",
      name: CLAUDE_NAME,
      state: "ready",
      executable: "/opt/homebrew/bin/claude",
      version: "2.1.317",
      account: { email: "dev@example.com", plan: "max" },
      message: null,
      authMethod: "claude.ai",
      installCommand: CLAUDE_INSTALL,
      signInCommand: CLAUDE_SIGN_IN,
    });
    expect(queries[0]?.options).toMatchObject({
      persistSession: false,
      settings: { disableAllHooks: true },
      mcpServers: {},
      strictMcpConfig: true,
    });
    expect(queries[0]?.options.allowedTools).toBeUndefined();
    expect(queries[0]?.closed).toBe(true);
    await claude.status(false);
    expect(queries).toHaveLength(1);
  });

  test("is probed again once what Claude is given changes, and only then", async () => {
    const pooled = { CLAUDE_CODE_OAUTH_TOKEN: POOL_TOKEN };
    const givens: Given[] = [
      { vars: {}, account: "ana@example.com" },
      { vars: pooled, account: "ana@example.com" },
      { vars: pooled, account: "ana@example.com" },
      { vars: {}, account: "bo@example.com" },
    ];
    let given = NOTHING;
    const { claude, queries } = provider({ given: () => given });
    for (const next of givens) {
      given = next;
      await claude.status(false);
    }
    expect(queries.map((query) => query.options.env?.["CLAUDE_CODE_OAUTH_TOKEN"]))
      .toEqual([undefined, POOL_TOKEN, undefined]);
  });

  test("asked while a probe as the account before still runs, is probed as the account given "
    + "now", async () => {
    let given = NOTHING;
    const answered = Promise.withResolvers<undefined>();
    const { claude } = provider({
      given: () => given,
      start: (params) => {
        if (params.options.env?.["CLAUDE_CODE_OAUTH_TOKEN"] !== undefined) {
          return onToken(params);
        }
        const query = new FakeQuery(params);
        query.initializationResult = async () => {
          await answered.promise;
          return { ...INITIALIZED, account: { tokenSource: "none", apiKeySource: "none" } };
        };
        return query;
      },
    });
    const before = claude.status(false);
    await settle();
    given = ANA;
    expect(await claude.status(false))
      .toMatchObject({ state: "ready", account: { email: "ana@example.com" } });
    answered.resolve(undefined);
    expect(await before).toMatchObject({ state: "signed_out", account: null });
  });

  test("is kept by the account its probe ran as, one given while Claude was looked for",
    async () => {
      let given = NOTHING;
      let looked = false;
      const lookup = harnessGiven("/opt/homebrew/bin/claude", "2.1.317", () => given);
      const { claude } = provider({
        given: () => given,
        harness: async (env) => {
          if (!looked) {
            looked = true;
            await settle();
            given = ANA;
          }
          return await lookup(env);
        },
        start: (params) =>
          params.options.env?.["CLAUDE_CODE_OAUTH_TOKEN"] === undefined
            ? signedOut(params)
            : onToken(params),
      });
      expect(await claude.status(false))
        .toMatchObject({ state: "ready", account: { email: "ana@example.com" } });
      given = NOTHING;
      expect(await claude.status(false)).toMatchObject({ state: "signed_out", account: null });
    });

  test("is missing when no claude is found", async () => {
    const { claude } = provider({ harness: nowhere });
    expect(await claude.status(false)).toMatchObject({
      state: "missing",
      message: "Install Claude Code.",
      installCommand: CLAUDE_INSTALL,
    });
  });

  test("is signed out when the CLI has no account, key or gateway", async () => {
    const { claude } = provider({ start: signedOut });
    expect(await claude.status(false)).toMatchObject({
      state: "signed_out",
      account: null,
      message: "Sign in to Claude.",
      signInCommand: CLAUDE_SIGN_IN,
    });
    const { claude: copy } = provider({ start: signedOut, onHost: true });
    expect((await copy.status(false)).message)
      .toBe("Add a Claude account in Settings → Accounts.");
  });

  test("is ready as the account whose token it's given, of which Claude knows no email",
    async () => {
      const { claude } = provider({ given: () => ANA, start: onToken });
      expect((await claude.status(false)).account)
        .toEqual({ email: "ana@example.com", plan: null });
    });

  test("on a host is missing with no command to run there, and says Koyo puts it there",
    async () => {
      const { claude } = provider({ onHost: true, harness: nowhere });
      expect(reportHere(await claude.status(false), true)).toMatchObject({
        state: "missing",
        message: "Koyo puts Claude Code here itself, at the version on the Mac this host was "
          + "added from.",
        installCommand: null,
        signInCommand: null,
      });
    });

  test("is in error, with no command to sign in, when its probe fails", async () => {
    const { claude } = provider({
      start: () => {
        throw new Error("claude exited with code 1");
      },
    });
    expect(await claude.status(false)).toMatchObject({
      state: "error",
      message: "claude exited with code 1",
      installCommand: CLAUDE_INSTALL,
      signInCommand: null,
    });
  });
});

/** Starts a CLI that answers its probe as signed in by a token it knows no email of. */
const onToken: ClaudeDeps["start"] = (params) => {
  const query = new FakeQuery(params);
  query.initialized = {
    ...INITIALIZED,
    account: { tokenSource: "CLAUDE_CODE_OAUTH_TOKEN", apiKeySource: "none" },
  };
  return query;
};

/** Starts a CLI that answers its probe with no account, key or gateway. */
const signedOut: ClaudeDeps["start"] = (params) => {
  const query = new FakeQuery(params);
  query.initialized = { ...INITIALIZED, account: { tokenSource: "none", apiKeySource: "none" } };
  return query;
};

describe("a session", () => {
  test("with no claude to run ends saying so", async () => {
    const { claude } = provider({ harness: nowhere });
    const sink = new Sink();
    claude.open(spec(), sink);
    await settle();
    expect(sink.of("session.ended")).toEqual([{
      type: "session.ended",
      error: "Claude Code isn't installed. Install it, then send the message again.",
    }]);
  });

  test("on a host, with no claude to run, ends saying Koyo puts it there", async () => {
    const { claude } = provider({ onHost: true, harness: nowhere });
    const sink = new Sink();
    claude.open(spec(), sink);
    await settle();
    expect(sink.of("session.ended")).toEqual([{
      type: "session.ended",
      error: "Claude Code isn't installed. Koyo puts it here itself, at the version on the Mac "
        + "this host was added from: send the message again once it's here.",
    }]);
  });

  test("given an account's token Claude refuses, fails its turn saying where to replace it",
    async () => {
      const { claude, queries } = provider({ given: () => ANA });
      const sink = new Sink();
      const promptId = randomUUID();
      claude.open(spec(), sink).start(turnOf("Hi.", promptId));
      await settle();
      queries[0]?.send(success([promptId], { isError: true, apiStatus: 401, text: "Invalid" }));
      await settle();
      expect(sink.of("turn.finished")[0]?.failure).toMatchObject({
        kind: "auth",
        message: "Claude refused ana@example.com's token. Replace it in Settings → Accounts.",
      });
    });

  test("resumed asks for a conversation's turns only until it's found to have them", async () => {
    const asked: string[] = [];
    const answers = [false, true, false];
    const { claude } = provider({
      resumable: async (sessionId) => {
        asked.push(sessionId);
        return await Promise.resolve(answers.shift() === true);
      },
    });
    const resumed = spec({ resume: true });
    const opened = [];
    for (let time = 0; time < 3; time += 1) {
      const sink = new Sink();
      opened.push({ session: claude.open(resumed, sink), sink });
      await settle();
    }
    expect(asked).toEqual([resumed.sessionId, resumed.sessionId]);
    expect(opened.map(({ sink }) => sink.of("notice").length)).toEqual([1, 0, 0]);
    await Promise.all(opened.map(async ({ session }) => {
      await session.close();
    }));
  });

  test("resumes a conversation from the Claude folder the host runs in, as it's "
    + "given", async () => {
    const dir = scratch();
    const configDir = process.env["CLAUDE_CONFIG_DIR"];
    const copy = join(dir, "data", "harnesses", ".claude");
    process.env["CLAUDE_CONFIG_DIR"] = copy;
    const host = { main: "a".repeat(64), given: { path: [], vars: { CLAUDE_CONFIG_DIR: copy } } };
    const { claude, queries } = provider({
      harness: harnessGiven("/opt/homebrew/bin/claude", "2.1.317", () => NOTHING, host),
      resumable: async (sessionId, cwd) => {
        return (await getSessionMessages(sessionId, { dir: cwd, limit: 1 })).length > 0;
      },
    });
    const cwd = join(dir, "work");
    mkdirSync(cwd);
    const resumed = spec({ cwd, resume: true });
    const folder = await claude.conversations.folder(PLACES.of(cwd));
    expect(folder.startsWith(join(copy, "projects"))).toBe(true);
    mkdirSync(folder, { recursive: true });
    const { sessionId } = resumed;
    const said = { type: "user", message: { role: "user", content: "Where is it?" } };
    const entry = { ...said, parentUuid: null, uuid: randomUUID(), sessionId, cwd };
    writeFileSync(join(folder, `${sessionId}.jsonl`), `${JSON.stringify(entry)}\n`);

    const session = claude.open(resumed, new Sink());
    expect(await until(() => queries.length > 0, 2000)).toBe(true);
    expect(queries[0]?.options.resume).toBe(sessionId);
    expect(queries[0]?.options.env?.["CLAUDE_CONFIG_DIR"]).toBe(copy);
    await session.close();
    if (configDir === undefined) {
      delete process.env["CLAUDE_CONFIG_DIR"];
    } else {
      process.env["CLAUDE_CONFIG_DIR"] = configDir;
    }
  });
});

/** A stand-in for a token `claude setup-token` prints. */
const POOL_TOKEN = "sk-ant-oat01-ana";

/** What the gateway gives while ana@example.com is the account in use. */
const ANA: Given = { vars: { CLAUDE_CODE_OAUTH_TOKEN: POOL_TOKEN }, account: "ana@example.com" };

/** A provider whose queries answer a rewind of the files with `rewound`. */
function answering(rewound: RewindFilesResult): { claude: ClaudeProvider; queries: FakeQuery[] } {
  const queries: FakeQuery[] = [];
  const { claude } = provider({
    start: (params) => {
      const query = new FakeQuery(params);
      query.rewound = rewound;
      queries.push(query);
      return query;
    },
  });
  return { claude, queries };
}

function only(queries: readonly FakeQuery[]): FakeQuery {
  const [query] = queries;
  if (query === undefined) {
    throw new Error("No query started.");
  }
  return query;
}

const NO_RECORD = { canRewind: false, error: "No file checkpoint found for this message." };

describe("a conversation's files", () => {
  test("are asked after with nothing said to the model, and the process goes", async () => {
    const { claude, queries } = answering({
      canRewind: true,
      filesChanged: ["/work/a"],
      insertions: 1,
      deletions: 2,
    });
    expect(await claude.filesAt("s", "/work", "p")).toEqual({
      files: ["/work/a"],
      insertions: 1,
      deletions: 2,
    });
    const query = only(queries);
    expect(query.rewinds).toEqual([{ promptId: "p", dryRun: true }]);
    expect(query.options).toMatchObject({
      resume: "s",
      enableFileCheckpointing: true,
      mcpServers: {},
      strictMcpConfig: true,
    });
    expect(query.options.settings).toEqual({ disableAllHooks: true });
    expect(query.prompts).toEqual([]);
    expect(query.closed).toBe(true);
  });

  test("have nothing to say when it kept no record of them", async () => {
    const { claude } = answering(NO_RECORD);
    expect(await claude.filesAt("s", "/work", "p")).toBeNull();
  });

  test("go back for real only when asked to, and say when they can't", async () => {
    const { claude, queries } = answering(NO_RECORD);
    expect(claude.restoreFiles("s", "/work", "p")).rejects.toThrow("No file checkpoint found");
    await settle();
    const query = only(queries);
    expect(query.rewinds).toEqual([{ promptId: "p", dryRun: false }]);
    expect(query.closed).toBe(true);
  });

  test("can't be asked after without Claude Code", async () => {
    const { claude, queries } = provider({ harness: nowhere });
    expect(claude.filesAt("s", "/work", "p")).rejects.toThrow(HostError);
    expect(claude.restoreFiles("s", "/work", "p")).rejects.toThrow(HostError);
    await settle();
    expect(queries).toEqual([]);
  });
});

describe("going back", () => {
  const conversation = async (): Promise<string[]> => await Promise.resolve(["a", "b"]);

  test("finds the entry before a message", async () => {
    const { claude } = provider({ conversation });
    expect(await claude.entryBefore("s", "/work", "b")).toBe("a");
  });

  test("has nothing before the message that started it", async () => {
    const { claude } = provider({ conversation });
    expect(await claude.entryBefore("s", "/work", "a")).toBeNull();
  });

  test("refuses a message it doesn't have", async () => {
    const { claude } = provider({ conversation });
    expect(claude.entryBefore("s", "/work", "c")).rejects.toThrow(HostError);
    await settle();
  });
});

describe("a title", () => {
  test("comes from the smallest model, in a turn with no tools, settings or record", async () => {
    const { claude, queries } = provider();
    const prompt = "The test in a.test.ts fails one run in ten; find out why.";
    const titled = claude.title(prompt, "/work/a");
    await settle();
    const query = queries[0];
    const reply = "\"Flaky Test Investigation.\"\n";
    query?.send(success([], { text: reply }));
    expect(await titled).toBe(reply);
    expect(query?.options).toMatchObject({
      model: "haiku",
      tools: [],
      settingSources: [],
      persistSession: false,
      maxTurns: 1,
    });
    expect(query?.options.mcpServers).toBeUndefined();
    expect(query?.closed).toBe(true);
  });

  test("isn't one when the model's turn failed", async () => {
    const { claude, queries } = provider();
    const titled = claude.title("Hi.", "/work/a");
    await settle();
    queries[0]?.send(failed([], ["API Error: 529"]));
    expect(await titled).toBeUndefined();
  });
});
