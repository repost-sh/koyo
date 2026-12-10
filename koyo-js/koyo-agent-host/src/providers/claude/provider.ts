import {
  type PermissionMode,
  query,
  resolveSettings,
  type RewindFilesResult,
  type SDKControlInitializeResponse,
} from "@anthropic-ai/claude-agent-sdk";

import { errorMessage, log } from "../../log";
import { configIn, type Place, type Places } from "../../place/place";
import { hasTurns, messageIds } from "../../place/transcripts";
import type { CliStatus, Launch as CliLaunch } from "../../protocol/cli";
import type { Catalog, Command } from "../../protocol/methods";
import { HostError } from "../../protocol/wire";
import { type CliChat, cliEnv, type ProviderCli, refused } from "../cli";
import {
  ALL_CAPABILITIES,
  type Capabilities,
  type ChatView,
  type Config,
  type Conversations,
  DEFAULT_CONFIG,
  type FileChanges,
  type Provider,
  type ProviderReport,
  type ProviderSession,
  type SessionSink,
  type SessionSpec,
} from "../provider";
import { type Env, loginEnvironment } from "../shared/environment";
import type { Given } from "../shared/given";
import type { Harness } from "../shared/harnesses";
import { koyoCliInstructions } from "../shared/prompts";
import { type ByWhose, whose } from "../shared/whose";
import {
  commands,
  defaultModel,
  errorStatus,
  missingStatus,
  models,
  probe,
  readyStatus,
} from "./catalog";
import {
  claudeAdds,
  claudeArgs,
  claudeFiles,
  claudeOwn,
  claudeReport,
  writeClaudeFiles,
} from "./cli";
import { claudeConversations } from "./conversations";
import { once } from "./once";
import { filesOptions, modeOf, sessionInstructions, titleOptions } from "./options";
import { ClaudeSession, type Launch, type Start } from "./session";

/** What Claude's own settings choose for a folder, of what a chat may leave to them. */
export interface ClaudeSettings {
  /** The default mode they name. */
  readonly mode?: PermissionMode | undefined;
  /** The model they name. */
  readonly model?: string | undefined;
  /** The `ANTHROPIC_MODEL` their `env` sets, which the CLI takes ahead of `model`. */
  readonly envModel?: string | undefined;
}

/** What Claude needs from the machine, which tests give it their own of. */
export interface ClaudeDeps {
  /** The environment the CLI runs in, read once. */
  readonly environment: () => Promise<Env>;
  /**
   * What a process started now is given, as the gateway decides it (`readGiven`, docs/hosts.md
   * 5.2), of which Claude reads the account it then runs as, which its answers about its account
   * follow, and tells a switch by the variables. Read at every start, so a switch reaches the
   * next process.
   */
  readonly given: () => Given;
  /**
   * Whether this device is a host, where the Claude Code found is Koyo's copy, which Koyo puts
   * there and which runs on the account's token for hosts alone (docs/hosts.md 5.2).
   */
  readonly onHost: boolean;
  readonly start: Start;
  /**
   * Where `claude` is, its version and the environment it runs in now, under the login
   * environment `env` (`Harnesses`).
   */
  readonly harness: (env: Env) => Promise<Harness | undefined>;
  /** What Claude's own settings choose for `cwd`. */
  readonly settings: (cwd: string) => Promise<ClaudeSettings>;
  /** The place of each folder, where Claude runs for a chat there and keeps its conversations. */
  readonly places: Places;
  /** Whether a conversation has turns in its place to resume. */
  readonly resumable: (sessionId: string, cwd: string) => Promise<boolean>;
  /** The ids of a conversation's messages in its place, in order; none when it can't be read. */
  readonly conversation: (sessionId: string, cwd: string) => Promise<readonly string[]>;
  /** How long a stopped turn has to end before its process is closed. */
  readonly stopMs: number;
}

/** How long a title may take. */
const TITLE_MS = 60_000;
/** How long the CLI may take over a conversation's files. */
const FILES_MS = 30_000;
/** What a message is refused with while Claude Code is missing, by whose copy runs. */
const MISSING_CLI: ByWhose<string> = {
  person: "Claude Code isn't installed. Install it, then send the message again.",
  copy: "Claude Code isn't installed. Koyo puts it here itself, at the version on the Mac this "
    + "host was added from: send the message again once it's here.",
};
/** What a chat in Claude's own CLI is refused with while Claude Code is missing, likewise. */
const MISSING_CLI_CHAT: ByWhose<string> = {
  person: "Claude Code isn't installed. Install it, then open the chat again.",
  copy: "Claude Code isn't installed. Koyo puts it here itself, at the version on the Mac this "
    + "host was added from: open the chat again once it's here.",
};
const NO_RECORD_OF_FILES = "Claude has no record of the files from that message.";
const NOT_IN_CONVERSATION = "Claude's conversation doesn't have that message: it may have been "
  + "compacted away, or never reached it.";

/** What Claude needs that the host gives it. */
type FromHost = Pick<ClaudeDeps, "given" | "onHost" | "harness" | "places">;

/** What Claude needs that has a default the same for every host. */
const DEFAULTS: Omit<ClaudeDeps, keyof FromHost | "resumable" | "conversation"> = {
  environment: async () => await loginEnvironment(),
  start: (params) => query(params),
  settings: settingsOf,
  stopMs: 10_000,
};

interface Found extends Harness {
  /**
   * What the gateway gives, which the CLI's answers about its account follow, read before the
   * environment: a switch between the two reads is told at the next turn, never missed.
   */
  readonly given: Given;
}

export class ClaudeProvider implements Provider, ChatView {
  /** Its chats run in Koyo's chat view, which it runs itself. */
  readonly chatView: ChatView = this;
  readonly id = "claude";
  readonly capabilities: Capabilities = ALL_CAPABILITIES;
  /** Its sessions add a chat's brief to Claude Code's system prompt (`appended`). */
  readonly briefs = true;
  readonly clientMintsSessionId = true;
  /** Its conversations' files, the chat view's and its own CLI's alike. */
  readonly conversations: Conversations;

  readonly #deps: ClaudeDeps;
  readonly #env: Promise<Env>;
  /** Koyo's settings, of which Claude follows where `claude` is and how its own CLI starts. */
  #config: Config = DEFAULT_CONFIG;
  /** The CLI's initialize answers, by executable, version and what it signs in with. */
  readonly #inits = new Map<string, Promise<SDKControlInitializeResponse>>();
  /** The probes running, by the folder each runs in, which another probe there shares. */
  readonly #probes = new Map<string, Promise<SDKControlInitializeResponse>>();
  /** The slash commands of each folder Claude ran in. */
  readonly #commands = new Map<string, Command[]>();
  /** The conversations found to have turns, which they keep: transcripts only grow. */
  readonly #resumable = new Set<string>();

  constructor(deps: Partial<ClaudeDeps> & FromHost) {
    const { places } = deps;
    this.#deps = {
      ...DEFAULTS,
      resumable: async (sessionId, cwd) => await hasTurns(places.of(cwd), sessionId),
      conversation: async (sessionId, cwd) => await messageIds(places.of(cwd), sessionId),
      ...deps,
    };
    this.#env = this.#deps.environment();
    this.conversations = claudeConversations();
  }

  setConfig(config: Config): void {
    this.#config = config;
  }

  readonly cli: ProviderCli = {
    status: async (files) => await this.#cliStatus(files),
    launch: async (chat) => await this.#launchCli(chat),
    report: claudeReport,
  };

  instructions(): string {
    return sessionInstructions(this.#config.koyoTools, this.#config.progress);
  }

  async #cliStatus(files: string): Promise<CliStatus | null> {
    const found = await this.#found();
    if (found === undefined) {
      return null;
    }
    const config = this.#config;
    return {
      program: found.executable,
      adds: claudeAdds(config, claudeFiles(files)),
      arguments: claudeOwn(config),
      setup: null,
      instructions: koyoCliInstructions(config),
      marksTitle: true,
      takesChoices: true,
    };
  }

  /**
   * Starts Claude Code itself as a chat: in the chat's conversation while its transcript is
   * on disk to resume, else in a new one, whose id the reporter's first hook says.
   */
  async #launchCli(chat: CliChat): Promise<CliLaunch> {
    const found = await this.#found();
    if (found === undefined) {
      return refused(MISSING_CLI_CHAT[whose(this.#deps.onHost)]);
    }
    const place = this.#deps.places.of(chat.cwd);
    const config = configIn(this.#config, place);
    const files = claudeFiles(place.cliFiles(chat.files));
    const { conversation } = chat;
    const [resumes] = await Promise.all([
      conversation === null
        ? false
        : this.#deps.resumable(conversation, chat.cwd),
      writeClaudeFiles(files, chat.koyo, place),
    ]);
    return {
      state: "ready",
      program: found.executable,
      args: claudeArgs(resumes ? conversation : null, config, files, chat.ask),
      env: cliEnv(place.environment(found.env), config, this.id),
    };
  }

  async status(refresh: boolean): Promise<ProviderReport> {
    const found = await this.#found();
    const { onHost } = this.#deps;
    if (found === undefined) {
      return missingStatus(onHost);
    }
    try {
      return readyStatus(found, await this.#init(found, process.cwd(), refresh), onHost);
    } catch (error) {
      log.warn("Claude's status couldn't be read", error);
      return errorStatus(found, errorMessage(error));
    }
  }

  /**
   * What Claude offers in `cwd`, and the mode and the model a chat that names none runs with
   * there, as Claude's own settings and environment choose them: the CLI takes the model from
   * `ANTHROPIC_MODEL` ahead of the settings' `model`, and the one their `env` sets ahead of the
   * login shell's. Without `withCommands`, no probe runs in a folder no session ran in.
   */
  async catalog(cwd: string, withCommands = true): Promise<Catalog> {
    const [settings, found] = await Promise.all([
      this.#deps.settings(cwd),
      this.#found(),
    ]);
    const defaultMode = modeOrNull(settings.mode);
    if (found === undefined) {
      return { models: [], commands: [], defaultMode, defaultModel: null };
    }
    const init = this.#commands.has(cwd) || !withCommands
      ? await this.#init(found, cwd, false)
      : await this.#probe(found, cwd);
    const listed = models(init.models);
    const env = this.#deps.places.of(cwd).environment(found.env);
    const named = settings.envModel ?? env["ANTHROPIC_MODEL"] ?? settings.model;
    return {
      models: listed,
      commands: this.#commands.get(cwd) ?? [],
      defaultMode,
      defaultModel: defaultModel(named, listed),
    };
  }

  open(spec: SessionSpec, sink: SessionSink): ProviderSession {
    const place = this.#deps.places.of(spec.cwd);
    return new ClaudeSession(spec, sink, {
      place,
      launch: async (opening) => await this.#launch(opening, place),
      given: () => givenText(this.#deps.given()),
      start: this.#deps.start,
      commands: (cwd, list) => {
        this.#commands.set(cwd, commands(list));
      },
      stopMs: this.#deps.stopMs,
      onHost: this.#deps.onHost,
    });
  }

  /**
   * The reply of the smallest model asked for a title, in one turn with no tools and nothing
   * kept (4.5.7).
   */
  async title(prompt: string, cwd: string): Promise<string | undefined> {
    const found = await this.#found();
    if (found === undefined) {
      return undefined;
    }
    const place = this.#deps.places.of(cwd);
    return await once(this.#deps.start, {
      label: "Claude's title run",
      ms: TITLE_MS,
      prompt: titlePrompt(prompt),
      place,
      options: (spawn) => titleOptions({
        executable: found.executable,
        env: place.environment(found.env),
        cwd,
        spawn,
      }),
    }, async (conversation) => {
      let reply: string | undefined;
      for await (const frame of conversation) {
        if (frame.type === "result") {
          reply = frame.subtype === "success" && !frame.is_error ? frame.result : undefined;
          break;
        }
      }
      return reply;
    });
  }

  /** Where `claude` is and what it's started with now, what the gateway gives read. */
  async #found(): Promise<Found | undefined> {
    const login = await this.#env;
    const given = this.#deps.given();
    const harness = await this.#deps.harness(login);
    return harness === undefined ? undefined : { ...harness, given };
  }

  /** How a session of `spec`'s, in `place`, starts its CLI now. */
  async #launch(spec: SessionSpec, place: Place): Promise<Launch> {
    const [found, resumable] = await Promise.all([this.#found(), this.#hasTurns(spec)]);
    if (found === undefined) {
      throw new Error(MISSING_CLI[whose(this.#deps.onHost)]);
    }
    return {
      executable: found.executable,
      env: place.environment(found.env),
      resumable,
      given: givenText(found.given),
      account: found.given.account,
    };
  }

  async entryBefore(sessionId: string, cwd: string, promptId: string): Promise<string | null> {
    const ids = await this.#deps.conversation(sessionId, cwd);
    const at = ids.indexOf(promptId);
    if (at < 0) {
      throw new HostError("conflict", NOT_IN_CONVERSATION);
    }
    return ids[at - 1] ?? null;
  }

  async filesAt(sessionId: string, cwd: string, promptId: string): Promise<FileChanges | null> {
    const said = await this.#rewindFiles(sessionId, cwd, promptId, true);
    return said.canRewind
      ? {
          files: said.filesChanged ?? [],
          insertions: said.insertions ?? 0,
          deletions: said.deletions ?? 0,
        }
      : null;
  }

  async restoreFiles(sessionId: string, cwd: string, promptId: string): Promise<void> {
    const said = await this.#rewindFiles(sessionId, cwd, promptId, false);
    if (!said.canRewind) {
      throw new HostError("conflict", said.error ?? NO_RECORD_OF_FILES);
    }
    if ((said.skippedLinks ?? 0) > 0) {
      log.warn(`Claude left ${String(said.skippedLinks)} links as they were, going back`);
    }
  }

  /** Has a CLI that's told nothing rewind the files: no model, about half a second. */
  async #rewindFiles(
    sessionId: string,
    cwd: string,
    promptId: string,
    dryRun: boolean,
  ): Promise<RewindFilesResult> {
    const found = await this.#found();
    if (found === undefined) {
      throw new HostError("conflict", MISSING_CLI[whose(this.#deps.onHost)]);
    }
    const place = this.#deps.places.of(cwd);
    return await once(this.#deps.start, {
      label: "Claude's run over a conversation's files",
      ms: FILES_MS,
      place,
      options: (spawn) => filesOptions(
        { executable: found.executable, env: place.environment(found.env), cwd, spawn },
        sessionId,
      ),
    }, async (conversation) => {
      await conversation.initializationResult();
      return await conversation.rewindFiles(promptId, { dryRun });
    });
  }

  /** Whether the conversation `spec` resumes has turns on disk, read until it's found to. */
  async #hasTurns(spec: SessionSpec): Promise<boolean> {
    if (!spec.resume || spec.sessionId === null) {
      return false;
    }
    if (this.#resumable.has(spec.sessionId)) {
      return true;
    }
    const { sessionId, cwd } = spec;
    const has = await this.#deps.resumable(sessionId, cwd);
    if (has) {
      this.#resumable.add(spec.sessionId);
    }
    return has;
  }

  /** The CLI's initialize answer for `found`, signed in as it says, probing for it once. */
  async #init(found: Found, cwd: string, refresh: boolean): Promise<SDKControlInitializeResponse> {
    const known = refresh ? undefined : this.#inits.get(key(found));
    return await (known ?? this.#probe(found, cwd));
  }

  /** Probes the CLI in `cwd`, which also tells that folder's slash commands. */
  async #probe(found: Found, cwd: string): Promise<SDKControlInitializeResponse> {
    const running = this.#probes.get(cwd);
    if (running !== undefined) {
      return await running;
    }
    const place = this.#deps.places.of(cwd);
    const probing = probe(this.#deps.start, place, {
      executable: found.executable,
      env: place.environment(found.env),
      cwd,
    });
    this.#probes.set(cwd, probing);
    this.#inits.set(key(found), probing);
    try {
      const init = await probing;
      this.#commands.set(cwd, commands(init.commands));
      return init;
    } catch (error) {
      this.#inits.delete(key(found));
      throw error;
    } finally {
      this.#probes.delete(cwd);
    }
  }
}

/**
 * What a CLI's initialize answer is kept by: all that decides it, the account it tells included,
 * which the gateway says.
 */
function key(found: Found): string {
  const { vars, account } = found.given;
  return JSON.stringify([found.executable, found.version, vars, account]);
}

/** The variables a process is given, as a text to tell a change by. */
function givenText(given: Given): string {
  return JSON.stringify(given.vars);
}

function modeOrNull(mode: PermissionMode | undefined): ReturnType<typeof modeOf> {
  return mode === undefined ? null : modeOf(mode);
}

function titlePrompt(prompt: string): string {
  return [
    "Write a title for a chat that starts with the message below: at most six words, plain",
    "text, no quotes and no closing period. Reply with the title alone.",
    "",
    "<message>",
    prompt.slice(0, 4000),
    "</message>",
  ].join("\n");
}

/** What Claude's settings choose for `cwd`, read as the CLI reads them. */
async function settingsOf(cwd: string): Promise<ClaudeSettings> {
  try {
    const { effective } = await resolveSettings({ cwd });
    return {
      mode: effective.permissions?.defaultMode,
      model: effective.model,
      envModel: effective.env?.["ANTHROPIC_MODEL"],
    };
  } catch (error) {
    log.debug("Claude's settings couldn't be read", error);
    return {};
  }
}
