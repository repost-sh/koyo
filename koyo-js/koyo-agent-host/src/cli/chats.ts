import { join } from "node:path";

import type { Places } from "../place/place";
import type {
  AskParams,
  CliChatSummary,
  CliStatus,
  Launch,
  LaunchParams,
  ReportParams,
  SetupParams,
} from "../protocol/cli";
import { HostError } from "../protocol/errors";
import type { CliChatId } from "../protocol/ids";
import { type Mode, NOTHING_BESIDE, type ProviderId } from "../protocol/model";
import { type CliReport, type Koyo, refused } from "../providers/cli";
import type { Provider } from "../providers/provider";
import type { CliChatRow, Store } from "../store/store";
import type { Threads } from "../threads/threads";

const NO_CLI = "This agent has no CLI Koyo runs a chat in: its chats run in Koyo's chat view.";
const NO_SETUP = "This agent's CLI takes no setup of Koyo's.";

export interface Options {
  readonly store: Store;
  /** The host's providers, and the clients that watch. */
  readonly threads: Pick<Threads, "provider" | "tell">;
  /** The folder of the files the providers' CLIs are started with, one folder each. */
  readonly files: string;
  /** The host's own Koyo, which a chat's CLI runs for Koyo's tools and to report. */
  readonly koyo: Koyo;
  /** The place of each folder: a chat in a container reports through the container's door. */
  readonly places: Places;
}

/**
 * The chats that run in a provider's own CLI, in Koyo's terminals. The host starts none of
 * them: it says what starts one (`LaunchCliChat`), keeps which conversation each is in, which the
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

  /** How `provider`'s chats run in its own CLI now, for `ListProviders`. */
  async status(provider: Provider): Promise<CliStatus | null> {
    return await provider.cli?.status(this.#files(provider.id)) ?? null;
  }

  /** Chat `chat` starts with `text` as its first message, the next time its CLI starts. */
  ask(params: AskParams): void {
    this.#asked.set(params.chat, params.text);
  }

  /**
   * What starts chat `chat`, in the conversation its CLI last said it's in, with what it was
   * asked as it was opened, which is said once: as the person's preferences and the machine's
   * settings have it, which are the defaults on a host nobody has spoken to.
   */
  async launch(params: LaunchParams): Promise<Launch> {
    const { store, threads, koyo, places } = this.#options;
    const provider = threads.provider(params.provider);
    if (provider.cli === undefined) {
      return refused(NO_CLI);
    }
    const contained = places.containerOf(params.cwd) !== null;
    const launch = await provider.cli.launch({
      cwd: params.cwd,
      conversation: store.cliChat(params.chat)?.conversation ?? null,
      ask: this.#asked.get(params.chat) ?? null,
      koyo: { ...koyo, door: contained ? places.door() : null },
      files: this.#files(provider.id),
    });
    if (launch.state === "ready") {
      store.addCliChat(params.chat, provider.id, params.cwd);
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
  report(params: ReportParams): { readonly output: string } {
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
  async setup(params: SetupParams): Promise<void> {
    const provider = this.#options.threads.provider(params.provider);
    if (provider.cli?.setup === undefined) {
      throw new HostError("bad_request", NO_SETUP);
    }
    await provider.cli.setup(params.on, this.#options.koyo, this.#files(provider.id));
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
    this.#options.threads.tell({ kind: "cliSummary", summary: after });
  }
}

function same(a: CliChatSummary, b: CliChatSummary): boolean {
  return a.state === b.state && a.title === b.title && a.said === b.said
    && a.beside.subagents === b.beside.subagents && a.beside.tasks === b.beside.tasks;
}
