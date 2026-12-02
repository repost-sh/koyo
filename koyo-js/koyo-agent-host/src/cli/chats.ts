import { join } from "node:path";

import type { CliChatSummary, CliStatus, Launch } from "../protocol/cli";
import type { CliChatId } from "../protocol/ids";
import type { Params, Result } from "../protocol/methods";
import { type Mode, NOTHING_BESIDE, type ProviderId } from "../protocol/model";
import { eventLine, HostError } from "../protocol/wire";
import { type CliReport, refused } from "../providers/cli";
import type { Provider } from "../providers/provider";
import type { CliChatRow, Store } from "../store/store";
import type { Threads } from "../threads/threads";

const NEVER_TOLD = "Koyo hasn't told its agent host its settings yet. Open Koyo, then open the "
  + "chat again.";
const NO_CLI = "This agent has no CLI Koyo runs a chat in: its chats run in Koyo's chat view.";
const NO_SETUP = "This agent's CLI takes no setup of Koyo's.";

export interface Options {
  readonly store: Store;
  /** The host's providers and settings, and the clients that watch. */
  readonly threads: Pick<Threads, "provider" | "configured" | "tell">;
  /** The folder of the files the providers' CLIs are started with, one folder each. */
  readonly files: string;
}

/**
 * The chats that run in a provider's own CLI, in Koyo's terminals. The host starts none of
 * them: it says what starts one (`cli.launch`), keeps which conversation each is in, which the
 * CLI says and may change under a running chat, and passes on what each reports of itself.
 * What a chat is doing is known only while this host runs: its CLI says it again as it goes on.
 */
export class CliChats {
  readonly #options: Options;
  /** Each chat this host heard from, as lists show it. */
  readonly #summaries = new Map<CliChatId, CliChatSummary>();
  /** The permission mode each chat's CLI last said it's in. */
  readonly #modes = new Map<CliChatId, Mode>();
  /** What each chat that hasn't started yet was asked as it was opened. */
  readonly #asked = new Map<CliChatId, string>();

  constructor(options: Options) {
    this.#options = options;
  }

  /** How `provider`'s chats run in its own CLI now, for `providers.status`. */
  async status(provider: Provider): Promise<CliStatus | null> {
    return await provider.cli?.status(this.#files(provider.id)) ?? null;
  }

  /** Chat `chat` starts with `text` as its first message, the next time its CLI starts. */
  ask(params: Params<"cli.ask">): void {
    this.#asked.set(params.chat, params.text);
  }

  /**
   * What starts chat `chat`, in the conversation its CLI last said it's in, with what it was
   * asked as it was opened, which is said once. A host no app told its settings refuses: it
   * doesn't know how the person wants the CLI started.
   */
  async launch(params: Params<"cli.launch">): Promise<Launch> {
    const { store, threads } = this.#options;
    if (!threads.configured) {
      return refused(NEVER_TOLD);
    }
    const provider = threads.provider(params.provider);
    if (provider.cli === undefined) {
      return refused(NO_CLI);
    }
    const launch = await provider.cli.launch({
      cwd: params.cwd,
      conversation: store.cliChat(params.chat)?.conversation ?? null,
      ask: this.#asked.get(params.chat) ?? null,
      koyo: { program: params.koyo, dataDir: params.dataDir },
      files: this.#files(provider.id),
    });
    if (launch.state === "ready") {
      store.addCliChat(params.chat, provider.id);
      this.#asked.delete(params.chat);
      this.#tell(params.chat, (before) => ({ ...before, beside: NOTHING_BESIDE }));
    }
    return launch;
  }

  /**
   * Takes what a chat's CLI reported: what its provider makes of it is kept, and told to the
   * clients that watch when it changes what lists show. A chat that was forgotten, whose CLI is
   * still ending, is answered and nothing more.
   */
  report(params: Params<"cli.report">): Result<"cli.report"> {
    const { store, threads } = this.#options;
    const mode = this.#modes.get(params.chat) ?? null;
    const cli = threads.provider(params.provider).cli;
    const said = cli?.report(params.event, params.payload, mode);
    const row = store.cliChat(params.chat);
    if (said !== undefined && row !== undefined) {
      this.#take(params.chat, row, said);
    }
    return { output: said?.output ?? "" };
  }

  /** Sets Koyo up in a provider's own CLI, or takes it out, for a CLI that takes a setup. */
  async setup(params: Params<"cli.setup">): Promise<void> {
    const provider = this.#options.threads.provider(params.provider);
    if (provider.cli?.setup === undefined) {
      throw new HostError("bad_request", NO_SETUP);
    }
    const koyo = { program: params.koyo, dataDir: params.dataDir };
    await provider.cli.setup(params.on, koyo, this.#files(provider.id));
  }

  /** Chat `chat` can't come back. */
  forget(chat: CliChatId): void {
    this.#options.store.forgetCliChat(chat);
    this.#summaries.delete(chat);
    this.#modes.delete(chat);
    this.#asked.delete(chat);
  }

  summaries(): CliChatSummary[] {
    return [...this.#summaries.values()];
  }

  #files(provider: ProviderId): string {
    return join(this.#options.files, provider);
  }

  /**
   * Keeps what `said` says of the chat. A conversation that starts under a running chat has no
   * title and nothing said yet: the ones of the conversation before it go. What its CLI runs
   * beside its turn is the process's, so it stays through a new conversation, and goes as the
   * CLI ends or starts again.
   */
  #take(chat: CliChatId, row: CliChatRow, said: CliReport): void {
    const { conversation } = said;
    const fresh = conversation !== undefined && conversation !== row.conversation;
    if (fresh) {
      this.#options.store.keepConversation(chat, conversation);
    }
    if (said.mode !== undefined) {
      this.#modes.set(chat, said.mode);
    }
    const before = this.#summaries.get(chat);
    const state = said.state ?? before?.state;
    if (state === undefined) {
      return;
    }
    const kept = fresh ? undefined : before;
    const running = said.beside ?? before?.beside ?? NOTHING_BESIDE;
    this.#keep({
      chat,
      provider: row.provider,
      state,
      title: said.title ?? kept?.title ?? null,
      said: said.said ?? kept?.said ?? null,
      beside: state === "ended" ? NOTHING_BESIDE : running,
    });
  }

  /** Chat `chat`'s summary becomes what `change` makes of it, if lists show the chat. */
  #tell(chat: CliChatId, change: (before: CliChatSummary) => CliChatSummary): void {
    const before = this.#summaries.get(chat);
    if (before !== undefined) {
      this.#keep(change(before));
    }
  }

  /** Keeps `after` as its chat's summary, and tells the clients that watch if it changed. */
  #keep(after: CliChatSummary): void {
    const before = this.#summaries.get(after.chat);
    if (before !== undefined && same(before, after)) {
      return;
    }
    this.#summaries.set(after.chat, after);
    this.#options.threads.tell(eventLine("cli.summary", after));
  }
}

function same(a: CliChatSummary, b: CliChatSummary): boolean {
  return a.state === b.state && a.title === b.title && a.said === b.said
    && a.beside.subagents === b.beside.subagents && a.beside.tasks === b.beside.tasks;
}
