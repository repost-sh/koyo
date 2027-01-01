import { type Machine, readMachine } from "../daemon/machine";
import { Readings } from "../daemon/readings";
import { log } from "../log";
import { Holds } from "../move/holds";
import type { Places } from "../place/place";
import { HostError } from "../protocol/errors";
import type { ThreadsEvent, Watcher } from "../protocol/events";
import type { RunId, ThreadId } from "../protocol/ids";
import { type CreateParams, type FilesBack, Preferences } from "../protocol/methods";
import {
  type Attachment,
  NOTHING_BESIDE,
  type Prompt,
  type ProviderId,
  type Thread,
  type ThreadSummary,
} from "../protocol/model";
import {
  type ChatView,
  type Config,
  configOf,
  noBrief,
  noChatView,
  noProvider,
  type Provider,
  refusingChatView,
} from "../providers/provider";
import type { Store } from "../store/store";
import { ThreadActor } from "./actor";
import { removeAttachments, sweepAttachments } from "./attachments";
import type { Context } from "./context";
import { newThread, opening } from "./records";
import type { Pictures } from "./renditions";
import { type Checkout, filesBack, rewind } from "./rewind";
import { summary } from "./rules";

/** How many sessions stay open at once (4.1). */
const MAX_SESSIONS = 4;

export interface Options {
  readonly store: Store;
  readonly providers: readonly Provider[];
  /** The folder the messages' attachments are in. */
  readonly attachments: string;
  /** The pictures among them, with their light copies. */
  readonly pictures: Pictures;
  /** The host's own `koyo` (`--koyo`), which a chat's session runs for Koyo's tools. */
  readonly koyo: string;
  /** The machine's settings, `machine.json` in the host's folder. */
  readonly machine: string;
  /** Where the newest usage reading the chats heard of each account is kept (`Readings`). */
  readonly readings: string;
  /** The place of each folder, where a chat there runs and its checkout's files are. */
  readonly places: Places;
  readonly now: () => string;
}

export class Threads {
  /** The holds of worktrees' chats for a move, each by the checkout's folder. */
  readonly holds: Holds;
  readonly #options: Options;
  readonly #providers: ReadonlyMap<ProviderId, Provider>;
  readonly #actors = new Map<ThreadId, ThreadActor>();
  readonly #watchers = new Set<Watcher>();
  /** The actors with a session open, the least recently used first. */
  #sessions: ThreadActor[] = [];
  /**
   * The person's preferences, as a client last set them, this host or one before it in the
   * folder: they're kept in the store, so a host nobody has spoken to since starts with them.
   */
  #preferences: Preferences;
  /** What the machine runs, as its `machine.json` said when the host last read it. */
  #machine: Machine;
  /** What the providers follow: the two together. */
  #config: Config;
  readonly #readings: Readings;

  constructor(options: Options) {
    this.#options = options;
    this.#providers = new Map(options.providers.map((provider) => [provider.id, provider]));
    this.#preferences = keptPreferences(options.store);
    this.#machine = readMachine(options.machine);
    this.#readings = new Readings(options.readings);
    this.#config = this.#follow();
    this.holds = new Holds({
      store: options.store,
      busy: (cwd) => this.#busyIn(cwd),
      held: (cwd, held) => {
        this.tell({ kind: "folderHeld", cwd, held });
      },
    });
  }

  /**
   * Settles what a host that stopped left live, as this one starts (4.1), and removes every file
   * of the attachments folder no thread names. Only a host that serves no client yet may sweep
   * so: a file a client sends up is named by no message until the message that attaches it is
   * sent (docs/remote.md 6.4).
   */
  recover(): void {
    const { store, attachments, pictures } = this.#options;
    for (const id of store.unsettledThreads()) {
      const parent = store.thread(id)?.parent;
      if (parent !== null && parent !== undefined) {
        this.actor(parent.threadId);
      }
      this.actor(id);
    }
    try {
      const named = new Set(store.allAttachments());
      sweepAttachments(attachments, named);
      pictures.sweep(named);
    } catch (error) {
      log.warn("Attachments no message names weren't swept", error);
    }
  }

  /** What the providers follow: the person's preferences on what the machine runs. */
  get config(): Config {
    return this.#config;
  }

  /**
   * Keeps the person's preferences, which the providers follow from now on, updates open sessions
   * that inherit `defaultMode`, and applies the rest to the next session a thread opens.
   */
  setPreferences(preferences: Preferences): void {
    const prevMode = this.#config.defaultMode;
    this.#options.store.keepPreferences(preferences);
    this.#preferences = preferences;
    this.#config = this.#follow();
    const nextMode = this.#config.defaultMode;
    if (nextMode !== prevMode) {
      for (const actor of this.#actors.values()) {
        actor.defaultModeChanged(nextMode);
      }
    }
  }

  /** Reads the machine's settings again, which the providers follow from now on. */
  reloadMachine(): void {
    this.#machine = readMachine(this.#options.machine);
    this.#config = this.#follow();
  }

  /** Tells the clients that follow the threads. */
  tell(event: ThreadsEvent): void {
    for (const watcher of this.#watchers) {
      watcher.tell(event);
    }
  }

  /** What the preferences come to on the machine, handed to every provider. */
  #follow(): Config {
    const config = configOf(this.#preferences, this.#machine, this.#options.koyo);
    for (const provider of this.#providers.values()) {
      provider.setConfig(config);
    }
    return config;
  }

  /** The provider `id`, or the host's first for `null`. */
  provider(id: ProviderId | null): Provider {
    const [first] = this.#providers.values();
    const provider = id === null ? first : this.#providers.get(id);
    if (provider === undefined) {
      throw noProvider(id);
    }
    return provider;
  }

  /**
   * Every thread as lists show it, and from now on each change to what they show: not a
   * subagent's, which shows where it started. A thread no one has worked on since the host
   * started is summed up from the store as it is. From now on each hold of a folder is told too,
   * as it's taken or ends, until `unwatch`.
   */
  watch(watcher: Watcher): ThreadSummary[] {
    this.#watchers.add(watcher);
    const { store } = this.#options;
    return store.chats().map((thread) =>
      this.#actors.get(thread.id)?.summary() ?? stored(store, thread));
  }

  /**
   * Provider `id`, or the host's first for `null`, with its chat view; refuses one whose chats
   * run in its own CLI only.
   */
  hosted(id: ProviderId | null): { readonly id: ProviderId; readonly chatView: ChatView } {
    const { id: found, chatView } = this.provider(id);
    if (chatView === null) {
      throw noChatView(found);
    }
    return { id: found, chatView };
  }

  /** A new chat, in a folder no move holds, with a brief only on a provider that tells it. */
  create(params: CreateParams): Thread {
    this.holds.refuse(params.cwd);
    const { id, chatView } = this.hosted(params.provider);
    if (params.brief !== null && !chatView.briefs) {
      throw noBrief(id);
    }
    const thread = newThread(params, id, this.#options.now());
    const actor = ThreadActor.create(this.#context(thread), thread);
    this.#actors.set(thread.id, actor);
    return actor.thread;
  }

  /** Forks `id` into a new chat branching from its current provider session. */
  async fork(id: ThreadId): Promise<Thread> {
    const source = this.actor(id).thread;
    this.holds.refuse(source.cwd);
    const chatView = this.#chatViewOf(source);
    if (!chatView.capabilities.fork || chatView.fork === undefined) {
      throw new HostError("conflict", "This chat's agent doesn't support forking conversations.");
    }
    if (source.sessionId === null) {
      throw new HostError("conflict", "Start a turn before forking this chat.");
    }
    const forkedSessionId = await chatView.fork(source.sessionId, source.cwd);
    const at = this.#options.now();
    const base = newThread({
      cwd: source.cwd,
      provider: source.provider,
      model: source.model,
      effort: source.effort,
      fast: source.fast,
      permission: source.permission,
      plan: source.plan,
      brief: source.brief,
      additionalDirectories: source.additionalDirectories,
      agent: source.agent,
      contextWindow: source.contextWindow,
    }, source.provider, at);
    const title = source.title === "" ? "Forked chat" : `${source.title} (fork)`;
    const thread: Thread = { ...base, title, titleSource: "user", sessionId: forkedSessionId };
    const actor = ThreadActor.create(this.#context(thread), thread);
    this.#actors.set(thread.id, actor);
    return actor.thread;
  }

  /** The thread's actor, or `thread_not_found`. */
  actor(id: ThreadId): ThreadActor {
    const known = this.#actors.get(id);
    if (known !== undefined) {
      return known;
    }
    const thread = this.#options.store.thread(id);
    if (thread === undefined) {
      throw new HostError("thread_not_found", "There is no such chat.");
    }
    const actor = ThreadActor.load(this.#context(thread), thread);
    this.#actors.set(id, actor);
    return actor;
  }

  /** Every picture of thread `id`, in its timeline's order, however far back. */
  pictures(id: ThreadId): Attachment[] {
    return this.#options.store.pictures(this.actor(id).thread.id);
  }

  /**
   * Ends the thread's live work and forgets it, its rows, its files and its subagents', which a
   * hold of its folder may have waited on.
   */
  delete(id: ThreadId): void {
    const actor = this.actor(id);
    const { store, attachments, pictures } = this.#options;
    const files = store.attachments(id);
    actor.dispose();
    for (const child of store.children(id)) {
      this.delete(child);
    }
    store.delete(id);
    this.#actors.delete(id);
    this.#sessions = this.#sessions.filter((each) => each !== actor);
    removeAttachments(attachments, files);
    pictures.remove(files);
    this.tell({ kind: "removed", threadId: id });
    this.holds.changed(actor.thread.cwd);
  }

  /** Tells the clients that watch threads what lists show of a chat now stored, not a subagent. */
  announce(thread: Thread): void {
    if (thread.parent === null) {
      this.tell({ kind: "summary", summary: stored(this.#options.store, thread) });
    }
  }

  /**
   * What going back to before run `runId` of thread `id` could do to the files, if anything: only
   * ever an offer, so what goes wrong finding out leaves the person going back without it.
   */
  async filesBack(id: ThreadId, runId: RunId): Promise<FilesBack | null> {
    const actor = this.actor(id);
    try {
      return await filesBack(actor, this.#chatViewOf(actor.thread), runId, this.#checkout(actor));
    } catch (error) {
      log.warn("Couldn't find out what going back would do to the files", error);
      return null;
    }
  }

  /**
   * Goes back to before run `runId` of thread `id`, its files too if `restoreFiles`, and says what
   * the person said then (C11).
   */
  async rewind(id: ThreadId, runId: RunId, restoreFiles: boolean): Promise<Prompt> {
    const actor = this.actor(id);
    this.holds.refuse(actor.thread.cwd);
    const prompt = await rewind(actor, this.#chatViewOf(actor.thread), runId, {
      ...this.#checkout(actor),
      restoreFiles,
      now: () => this.#options.now(),
    });
    for (const child of this.#options.store.orphans(id)) {
      this.delete(child);
    }
    return prompt;
  }

  /** The checkout `actor`'s chat works in. */
  #checkout(actor: ThreadActor): Checkout {
    return {
      place: this.#options.places.of(actor.thread.cwd),
      othersAtWork: () => this.#othersAtWork(actor),
    };
  }

  /** Whether another chat is at work in the checkout of `actor`'s. */
  #othersAtWork(actor: ThreadActor): boolean {
    const { cwd } = actor.thread;
    return [...this.#actors.values()].some((other) => {
      return other !== actor && other.thread.cwd === cwd && other.busy();
    });
  }

  /**
   * The chats of folder `cwd`, not subagents, in the order of their ids, each with whether it's
   * busy as `busy` says: what a move of the worktree takes, and waits for.
   */
  chatsIn(cwd: string): { threadId: ThreadId; atWork: boolean }[] {
    const chats = this.#options.store.threadsIn(cwd).filter(({ parent }) => parent === null);
    return chats.map(({ id }) => ({ threadId: id, atWork: this.#actors.get(id)?.busy() === true }));
  }

  /** The chats of folder `cwd` busy as `busy` says, in the order of their ids: not subagents'. */
  #busyIn(cwd: string): ThreadId[] {
    return this.chatsIn(cwd).filter(({ atWork }) => atWork).map(({ threadId }) => threadId);
  }

  /** Whether any thread has a live run, runs a task in the background or waits on its person. */
  busy(): boolean {
    return [...this.#actors.values()].some((actor) => actor.busy());
  }

  /** `watcher` follows the threads no more. */
  unwatch(watcher: Watcher): void {
    this.#watchers.delete(watcher);
  }

  /** Stops every live run as the host and closes every session (4.1). */
  async shutdown(): Promise<void> {
    const actors = [...this.#actors.values()];
    await Promise.all(actors.map(async (actor) => {
      await actor.shutdown("host");
    }));
  }

  /**
   * The chat view of the thread's provider; one that refuses every turn, saying why, when this
   * host doesn't have the provider or has it without a chat view.
   */
  #chatViewOf(thread: Thread): ChatView {
    const provider = this.#providers.get(thread.provider);
    return provider === undefined
      ? refusingChatView(noProvider(thread.provider))
      : provider.chatView ?? refusingChatView(noChatView(provider.id));
  }

  #context(thread: Thread): Context {
    const place = this.#options.places.of(thread.cwd);
    return {
      store: this.#options.store,
      chatView: this.#chatViewOf(thread),
      config: () => this.config,
      place,
      attachments: this.#options.attachments,
      pictures: this.#options.pictures,
      now: this.#options.now,
      summarized: (shown) => {
        this.tell({ kind: "summary", summary: shown });
      },
      changed: (changed) => {
        this.holds.changed(changed.cwd);
      },
      holds: this.holds,
      limited: (limits) => {
        this.#readings.heard(limits, this.#options.now());
        this.tell({ kind: "accountLimits", limits });
      },
      sessionUsed: (actor) => {
        this.#used(actor);
      },
      spawn: (child, prompt, stop) => {
        const actor = ThreadActor.subagent(this.#context(child), child, prompt, stop);
        this.#actors.set(child.id, actor);
        return actor;
      },
    };
  }

  /** Keeps `actor`'s session, closing the least recently used idle ones past the limit. */
  #used(actor: ThreadActor): void {
    const open = [...this.#sessions.filter((each) => each !== actor && each.hasSession()), actor];
    let over = open.length - MAX_SESSIONS;
    const kept: ThreadActor[] = [];
    for (const each of open) {
      if (over > 0 && each !== actor && each.closeSession()) {
        over -= 1;
      } else {
        kept.push(each);
      }
    }
    this.#sessions = kept;
  }
}

/**
 * The person's preferences as the store has them, read as `SetPreferences` reads them; the
 * defaults where none were kept, or where what another build kept can't be read, until a client
 * sets them again.
 */
function keptPreferences(store: Store): Preferences {
  const kept = store.preferences();
  const read = Preferences.safeParse(kept ?? {});
  if (!read.success) {
    log.warn("The preferences Koyo's agent host kept can't be read", read.error);
    return Preferences.parse({});
  }
  return read.data;
}

/** `thread` as lists show it, summed up from the store as it is. */
function stored(store: Store, thread: Thread): ThreadSummary {
  const said = store.said(thread.id);
  const words = said === null ? null : opening(said.text);
  return summary(thread, store.state(thread.id), words, NOTHING_BESIDE);
}
