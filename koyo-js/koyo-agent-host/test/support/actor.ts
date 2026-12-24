import type { Place } from "../../src/place/place";
import type { ThreadEvent } from "../../src/protocol/events";
import type { ThreadId } from "../../src/protocol/ids";
import type { AccountLimits } from "../../src/protocol/limits";
import type { Rows } from "../../src/protocol/methods";
import type { Item, ThreadSummary } from "../../src/protocol/model";
import { FakeProvider } from "../../src/providers/fake";
import { type Capabilities, type Config, DEFAULT_CONFIG } from "../../src/providers/provider";
import type { Change } from "../../src/store/store";
import { Store } from "../../src/store/store";
import { ThreadActor } from "../../src/threads/actor";
import type { Context } from "../../src/threads/context";
import { textPrompt } from "../../src/threads/records";
import { Pictures } from "../../src/threads/renditions";
import { PLACES } from "./places";
import { thread } from "./records";
import { scratch } from "./scratch";
import { settle } from "./wait";

export class Harness {
  readonly store = Store.open(":memory:");
  readonly provider: FakeProvider;
  readonly summaries: ThreadSummary[] = [];
  /** What responses said of the account's limits. */
  readonly limits: AccountLimits[] = [];
  /** The actors that ran a turn, as the threads' session pool hears of them. */
  readonly used: ThreadActor[] = [];
  /** The actors of the subagents' threads. */
  readonly children: ThreadActor[] = [];
  /** What the actor told its subscriber. */
  readonly events: ThreadEvent[] = [];
  readonly id: ThreadId;
  /** Koyo's settings, as the actor reads them. */
  config: Config = DEFAULT_CONFIG;
  /** Where the thread's folder is: this machine. */
  readonly #place: Place;
  #tick = 0;
  #actor: ThreadActor | undefined;

  constructor(
    capabilities: Partial<Capabilities> = {},
    given: Partial<Change> = {},
    clientMintsSessionId = true,
  ) {
    this.provider = new FakeProvider({ capabilities, clientMintsSessionId });
    const chat = given.thread ?? thread();
    this.id = chat.id;
    this.#place = PLACES.of(chat.cwd);
    this.store.commit(chat.id, { ...given, thread: chat });
  }

  /** The thread's actor, loaded from the store the first time it's wanted. */
  get actor(): ThreadActor {
    this.#actor ??= this.load();
    return this.#actor;
  }

  /** A new actor for the thread, as a host starting over makes. */
  load(): ThreadActor {
    const stored = this.store.thread(this.id);
    if (stored === undefined) {
      throw new Error("The thread isn't stored.");
    }
    const actor = ThreadActor.load(this.#context(), stored);
    actor.open({ tell: (event) => this.events.push(event) }, null);
    this.#actor = actor;
    return actor;
  }

  rows(): Rows {
    return this.store.latest(this.id, 100);
  }

  /** The thread's items in timeline order, with their text as the store has it. */
  items(): Item[] {
    return this.rows().items;
  }

  /** The text each row grew by, as the subscriber was told it. */
  appends(): string[] {
    return this.events.flatMap((event) => event.kind === "appended" ? [event.text] : []);
  }

  close(): void {
    this.#actor?.dispose();
    this.store.close();
  }

  #context(): Context {
    return {
      store: this.store,
      chatView: this.provider,
      config: () => this.config,
      place: this.#place,
      attachments: "/attachments",
      pictures: Pictures.open("/attachments", scratch()),
      now: () => {
        this.#tick += 1;
        return new Date(Date.UTC(2026, 10, 3, 18, 0, this.#tick)).toISOString();
      },
      summarized: (summary) => {
        this.summaries.push(summary);
      },
      changed: () => {},
      holds: { refuse: () => {} },
      limited: (limits) => {
        this.limits.push(limits);
      },
      sessionUsed: (actor) => {
        this.used.push(actor);
      },
      spawn: (child, prompt, stop) => {
        const actor = ThreadActor.subagent(this.#context(), child, prompt, stop);
        this.children.push(actor);
        return actor;
      },
    };
  }
}

export const prompt = textPrompt;

const harnesses: Harness[] = [];

/** A harness that `closeHarnesses`, which a test file runs after each test, closes. */
export function harness(...args: ConstructorParameters<typeof Harness>): Harness {
  const made = new Harness(...args);
  harnesses.push(made);
  return made;
}

/** Closes every harness `harness` made. */
export function closeHarnesses(): void {
  for (const made of harnesses.splice(0)) {
    made.close();
  }
}

/** Starts a turn and has the session say it started. */
export async function running(chats: Harness, text = "Find the flaky test."): Promise<void> {
  chats.actor.send(prompt(text), "auto");
  chats.provider.session.started();
  await settle();
}
