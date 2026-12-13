import { randomUUID } from "node:crypto";
import { join } from "node:path";

import { z } from "zod";

import { koyoServerHere } from "../../place/here";
import { opening } from "../../threads/records";
import { cliConfig, type CliReport, type Koyo, NOTHING_REPORTED } from "../cli";
import type { Config } from "../provider";
import { keepFile, parsedJson } from "../shared/files";
import { KOYO_READS, KOYO_TOOLS_PROMPT, KOYO_WITHHELD } from "../shared/prompts";

export const OPENCODE = "opencode";

/**
 * The variable opencode reads configuration from, over its own files', and that a chat's
 * private server reads as its terminal has it (measured on 2.4.3).
 */
export const CONFIG_ENV = "OPENCODE_CONFIG_CONTENT";

/**
 * Koyo's own arguments for a chat's opencode: a server of its own, rather than the one every
 * opencode of the person's shares, so the plugin that reports the chat runs in the chat's
 * terminal, under its environment, and hears of this chat's sessions alone.
 */
export const OPENCODE_ADDS: readonly string[] = ["--standalone"];

/** The files a chat's opencode is started with, in opencode's folder among the host's. */
export interface OpencodeFiles {
  /** What Koyo adds to opencode's own instructions. */
  readonly instructions: string;
  /** The plugin that reports the chat to the host: a folder whose `server.js` opencode loads. */
  readonly plugin: string;
}

export function opencodeFiles(folder: string): OpencodeFiles {
  return {
    instructions: join(folder, "instructions.md"),
    plugin: join(folder, "plugin"),
  };
}

/**
 * What the person's settings come to as opencode's arguments: their own. Its full-screen
 * interface takes no model, effort or permission mode at launch, which the person picks in it
 * (measured on 2.4.3).
 */
export function opencodeOwn(config: Config): string[] {
  return [...cliConfig(config, OPENCODE).arguments];
}

/** A new conversation's id, which opencode creates the session under as it starts. */
export function newSession(): string {
  return `ses_${randomUUID().replaceAll("-", "")}`;
}

/**
 * The arguments a chat's opencode starts with, in `session`: opencode continues it, or creates
 * it under that id. Koyo's come first and the person's last, so theirs win where the CLI takes
 * one value. What the person asked as they opened the chat, `ask`, is its first message.
 */
export function opencodeArgs(session: string, config: Config, ask: string | null): string[] {
  return [
    ...OPENCODE_ADDS,
    "--session",
    session,
    ...(ask === null ? [] : ["--prompt", ask]),
    ...opencodeOwn(config),
  ];
}

/** OpenCode's configuration, of what Koyo joins its own to, in opencode's own words (2.4.3). */
const OpencodeConfig = z.looseObject({
  plugins: z.array(z.unknown()).optional(),
  instructions: z.array(z.string()).optional(),
  mcp: z.looseObject({ servers: z.record(z.string(), z.unknown()).optional() }).optional(),
  permission: z.record(z.string(), z.unknown()).optional(),
});

/**
 * The configuration a chat's opencode reads, as text: the person's own, `theirs`, as their
 * settings give it, with Koyo's joined to it. Koyo's plugin reports the chat, started with the
 * `koyo` that reports and the data folder it serves; with Koyo's tools on, their server goes
 * with theirs, as this machine starts it, where opencode runs its chats; Koyo's reads run without
 * asking and what Koyo withholds is denied, unless a permission of theirs says otherwise, and
 * while Koyo's instructions are on, how to use them. `null` when theirs can't be read as
 * opencode's.
 */
export function opencodeConfig(
  theirs: string | undefined,
  config: Config,
  files: OpencodeFiles,
  koyo: Koyo,
): string | null {
  const read = OpencodeConfig.safeParse(theirs === undefined ? {} : parsedJson(theirs));
  if (!read.success) {
    return null;
  }
  const given = read.data;
  const plugin = {
    package: files.plugin,
    options: { program: koyo.program, dataDir: koyo.dataDir },
  };
  const plugins = [...given.plugins ?? [], plugin];
  if (config.koyoTools === null) {
    return JSON.stringify({ ...given, plugins });
  }
  const entry = koyoServerHere(koyo.program);
  const server = {
    type: "local",
    command: [entry.command, ...entry.args],
    environment: { KOYO_DATA_DIR: koyo.dataDir },
  };
  const permission = Object.fromEntries([
    ...KOYO_READS.map((tool): [string, string] => [`koyo_${tool}`, "allow"]),
    ...KOYO_WITHHELD.map((tool): [string, string] => [`koyo_${tool}`, "deny"]),
  ]);
  return JSON.stringify({
    ...given,
    plugins,
    ...(config.instructions
      ? { instructions: [...given.instructions ?? [], files.instructions] }
      : {}),
    mcp: { ...given.mcp, servers: { ...given.mcp?.servers, koyo: server } },
    permission: { ...permission, ...given.permission },
  });
}

/**
 * The plugin opencode loads in a chat's server, which runs `koyo cli-chat report opencode
 * <event>` with what it heard, one report after another so they arrive in order, and none that
 * says again what the one before said. A session without a parent is the person's; one with a
 * parent is a subagent of the chat, at work from its execution's start to its end. The last
 * text of the person's is what it said. A permission it asks, or a question its question tool
 * puts as a form, waits on the person until it's answered (measured on 2.4.3).
 */
const PLUGIN = `import { spawn } from "node:child_process"

export default {
  id: "koyo",
  setup: async (ctx) => {
    const { program, dataDir } = ctx.options
    const parents = new Map()
    const working = new Set()
    const texts = new Map()
    let reported = Promise.resolve()
    let last = ""
    const report = (event, payload) => {
      const said = event + JSON.stringify(payload)
      if (said === last) {
        return
      }
      last = said
      reported = reported.then(() => new Promise((done) => {
        const words = ["cli-chat", "report", "opencode", event, "--data-dir", dataDir]
        const child = spawn(program, words, { stdio: ["pipe", "ignore", "ignore"] })
        child.on("error", done)
        child.on("close", done)
        child.stdin.end(JSON.stringify(payload))
      }))
    }
    const own = (session) => !parents.get(session)
    const subagents = () => Array.from(working).filter((session) => !own(session)).length
    const ended = new AbortController()
    void (async () => {
      for await (const event of ctx.event.subscribe({ signal: ended.signal })) {
        const data = event.data ?? {}
        const session = data.sessionID
        switch (event.type) {
          case "session.created":
            parents.set(session, data.parentID ?? null)
            break
          case "session.inbox.enqueued":
            if (own(session) && data.item?.type === "user") {
              report("prompt", { session })
            }
            break
          case "session.execution.started":
            working.add(session)
            texts.delete(session)
            report(own(session) ? "working" : "subagents", { subagents: subagents() })
            break
          case "session.execution.succeeded":
          case "session.execution.failed":
          case "session.execution.interrupted":
            working.delete(session)
            if (own(session)) {
              report("idle", { said: texts.get(session) ?? null, subagents: subagents() })
            } else {
              report("subagents", { subagents: subagents() })
            }
            break
          case "session.text.ended":
            if (own(session)) {
              texts.set(session, data.text)
            }
            break
          case "permission.asked":
          case "form.created":
            report("needs_you", {})
            break
          case "permission.replied":
          case "form.replied":
          case "form.cancelled":
            report("working", { subagents: subagents() })
            break
          case "session.renamed":
            if (own(session)) {
              report("title", { title: data.title })
            }
            break
        }
      }
    })()
    return () => ended.abort()
  },
}
`;

/**
 * Writes the files `opencodeConfig` names under `config`: the reporter's plugin, and Koyo's
 * instructions while it gives them. Each start writes them, and they read the same until Koyo
 * moves.
 */
export async function writeOpencodeFiles(files: OpencodeFiles, config: Config): Promise<void> {
  const instructed = config.koyoTools !== null && config.instructions;
  await Promise.all([
    keepFile(join(files.plugin, "server.js"), PLUGIN),
    ...(instructed ? [keepFile(files.instructions, `${KOYO_TOOLS_PROMPT}\n`)] : []),
  ]);
}

/** What the plugin gives the reporter, of what says something of the chat. */
const Given = z.object({
  session: z.string().min(1).optional(),
  said: z.string().nullable().optional(),
  title: z.string().optional(),
  subagents: z.number().int().nonnegative().optional(),
});

/**
 * What the plugin's report `event`, given `payload`, says of the chat. A prompt of the
 * person's says which conversation the chat is in, as they may start or open another in it;
 * a turn is at work from its start to its end, but while opencode asks the person.
 */
export function opencodeReport(event: string, payload: unknown): CliReport {
  const parsed = Given.safeParse(payload);
  const given = parsed.success ? parsed.data : {};
  const beside = given.subagents === undefined
    ? undefined
    : { subagents: given.subagents, tasks: 0 };
  switch (event) {
    case "prompt": {
      return { conversation: given.session, state: "working", output: "" };
    }
    case "working": {
      return { state: "working", beside, output: "" };
    }
    case "needs_you": {
      return { state: "needs_you", output: "" };
    }
    case "idle": {
      const said = opening(given.said ?? "") ?? undefined;
      return { state: "idle", said, beside, output: "" };
    }
    case "subagents": {
      return { beside, output: "" };
    }
    case "title": {
      return { title: given.title, output: "" };
    }
    default: {
      return NOTHING_REPORTED;
    }
  }
}
