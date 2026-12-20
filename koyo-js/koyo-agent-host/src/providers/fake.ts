import type { Places } from "../place/place";
import type { Catalog, Model } from "../protocol/methods";
import type { Mode, ProviderId, RequestPayload, Response } from "../protocol/model";
import { type CliChat, type ProviderCli, refused } from "./cli";
import { FAKE_CLI, fakeLaunch, fakeReport } from "./fake-cli";
import {
  ALL_CAPABILITIES,
  type Capabilities,
  type ChatView,
  type Config,
  type DriverEvent,
  type FileChanges,
  type ItemBody,
  type Outcome,
  type PlanAnswer,
  type Provider,
  type ProviderReport,
  providerReport,
  type ProviderSession,
  type SessionChange,
  type SessionSink,
  type SessionSpec,
  type TurnInput,
} from "./provider";

/**
 * The models it offers, as a provider's catalog lists them: one that thinks at every effort and
 * runs in Auto, and one that thinks at two and can't.
 */
const FAKE_MODELS: readonly Model[] = [
  {
    id: "fake-deep",
    name: "Fake Deep",
    label: "Fake Deep",
    runs: null,
    efforts: ["low", "medium", "high", "xhigh", "max"],
    fast: false,
    auto: true,
  },
  {
    id: "fake-quick",
    name: "Fake Quick",
    label: "Fake Quick",
    runs: null,
    efforts: ["low", "high"],
    fast: false,
    auto: false,
  },
];

/** What a session does as a turn starts, beside recording it. */
type OnStart = (session: FakeSession, turn: TurnInput) => void;

export interface FakeOptions {
  readonly id?: ProviderId;
  readonly name?: string;
  /** What it can do, everything unless said otherwise. */
  readonly capabilities?: Partial<Capabilities>;
  readonly clientMintsSessionId?: boolean;
  readonly onStart?: OnStart;
  /** The host's places, which its sessions find their chat's place in. */
  readonly places?: Places;
}

export class FakeProvider implements Provider, ChatView {
  /** Its chats run in Koyo's chat view, which it runs itself. */
  readonly chatView: ChatView = this;
  readonly id: ProviderId;
  readonly capabilities: Capabilities;
  readonly briefs = true;
  readonly clientMintsSessionId: boolean;
  /** Every session opened, the latest last. */
  readonly sessions: FakeSession[] = [];
  /** The reply `title` gives; `undefined` gives none. */
  nextTitle: string | undefined;
  /** Makes `open` fail, as a missing CLI does. */
  failOpen: Error | undefined;
  /** Koyo's settings, as they were last given. */
  config: Config | undefined;
  /** The default mode its own settings name. */
  settingsMode: Mode | null = null;
  /** The model its own settings name. */
  settingsModel: string | null = null;
  /** What `entryBefore` says, or the error it refuses with. */
  entry: string | null | Error = null;
  /** What `filesAt` says, or the error it fails with. */
  changes: FileChanges | null | Error = null;
  /** The prompts whose files were put back, in order. */
  readonly restored: string[] = [];
  /** What `restoreFiles` does to the disk, which may be to fail. */
  onRestore: (() => void) | undefined;
  /** Makes `launch` refuse, with these words. */
  refuseLaunch: string | undefined;
  /** Every chat its CLI was started as, the latest last. */
  readonly launches: CliChat[] = [];
  readonly #name: string;
  readonly #onStart: OnStart | undefined;
  readonly #places: Places | undefined;

  constructor(options: FakeOptions = {}) {
    this.id = options.id ?? "fake";
    this.#name = options.name ?? "Fake";
    this.capabilities = { ...ALL_CAPABILITIES, ...options.capabilities };
    this.clientMintsSessionId = options.clientMintsSessionId ?? true;
    this.#onStart = options.onStart;
    this.#places = options.places;
  }

  setConfig(config: Config): void {
    this.config = config;
  }

  async entryBefore(_sessionId: string, _cwd: string, _promptId: string): Promise<string | null> {
    const { entry } = this;
    return await (entry instanceof Error ? Promise.reject(entry) : Promise.resolve(entry));
  }

  async filesAt(_sessionId: string, _cwd: string, _promptId: string): Promise<FileChanges | null> {
    const { changes } = this;
    return await (changes instanceof Error ? Promise.reject(changes) : Promise.resolve(changes));
  }

  async restoreFiles(_sessionId: string, _cwd: string, promptId: string): Promise<void> {
    this.onRestore?.();
    this.restored.push(promptId);
    await Promise.resolve();
  }

  /** The session opened last. */
  get session(): FakeSession {
    const session = this.sessions.at(-1);
    if (session === undefined) {
      throw new Error("No session was opened.");
    }
    return session;
  }

  async status(_refresh: boolean): Promise<ProviderReport> {
    return await Promise.resolve(providerReport({
      provider: this.id,
      name: this.#name,
      state: "ready",
    }));
  }

  async catalog(_cwd: string): Promise<Catalog> {
    return await Promise.resolve({
      models: [...FAKE_MODELS],
      commands: [],
      defaultMode: this.settingsMode,
      defaultModel: this.settingsModel,
    });
  }

  open(spec: SessionSpec, sink: SessionSink): ProviderSession {
    if (this.failOpen !== undefined) {
      throw this.failOpen;
    }
    const session = new FakeSession(spec, sink, this.#onStart, this.#places);
    this.sessions.push(session);
    return session;
  }

  async title(_prompt: string, _cwd: string): Promise<string | undefined> {
    return await Promise.resolve(this.nextTitle);
  }

  instructions(): string | null {
    return null;
  }

  /** Its CLI, a few lines of shell, as the chat it's started as. */
  readonly cli: ProviderCli = {
    status: async () =>
      await Promise.resolve({
        program: FAKE_CLI,
        adds: [],
        arguments: [],
        setup: null,
        instructions: null,
        marksTitle: false,
        takesChoices: true,
      }),
    launch: async (chat) => {
      if (this.refuseLaunch !== undefined) {
        return await Promise.resolve(refused(this.refuseLaunch));
      }
      this.launches.push(chat);
      const conversation = chat.conversation ?? `fake-${String(this.launches.length)}`;
      return await Promise.resolve(fakeLaunch(chat.koyo, this.id, conversation));
    },
    report: fakeReport,
  };
}

/** A question the session asked, with the answer to come and a way to stop waiting for it. */
export interface Asked {
  readonly answer: Promise<Response>;
  readonly withdraw: () => void;
}

export class FakeSession implements ProviderSession {
  readonly spec: SessionSpec;
  /** The host's places, which its chat's place is found in; none for a fake told none. */
  readonly places: Places | undefined;
  readonly #sink: SessionSink;
  readonly turns: TurnInput[] = [];
  readonly steers: TurnInput[] = [];
  readonly changes: SessionChange[] = [];
  readonly subagentsStopped: string[] = [];
  interrupts = 0;
  killed = false;
  closed = false;
  /** Whether the running turn takes a message; a turn about to end doesn't. */
  steerable = true;
  /** What a settings change does to the session. */
  configures: "applied" | "reopen" = "applied";
  /** Makes `interrupt` fail, as a process that stopped answering does. */
  failInterrupt: Error | undefined;

  readonly #onStart: OnStart | undefined;
  /** What waits for the session to be asked to stop its turn, each told once it is. */
  readonly #stops: (() => void)[] = [];

  constructor(spec: SessionSpec, sink: SessionSink, onStart?: OnStart, places?: Places) {
    this.spec = spec;
    this.places = places;
    this.#sink = sink;
    this.#onStart = onStart;
  }

  start(turn: TurnInput): void {
    this.turns.push(turn);
    this.#onStart?.(this, turn);
  }

  steer(turn: TurnInput): boolean {
    if (this.steerable) {
      this.steers.push(turn);
    }
    return this.steerable;
  }

  async interrupt(): Promise<void> {
    this.interrupts += 1;
    if (this.failInterrupt !== undefined) {
      throw this.failInterrupt;
    }
    for (const stop of this.#stops.splice(0)) {
      stop();
    }
    await Promise.resolve();
  }

  /** Resolves once the session is next asked to stop its turn, and the ask went through. */
  async stopped(): Promise<void> {
    const { promise, resolve } = Promise.withResolvers<undefined>();
    this.#stops.push(() => {
      resolve(undefined);
    });
    await promise;
  }

  configure(change: SessionChange): "applied" | "reopen" {
    this.changes.push(change);
    return this.configures;
  }

  kill(): void {
    this.killed = true;
  }

  async close(): Promise<void> {
    this.closed = true;
    await Promise.resolve();
  }

  /** Reports `event`, as a driver does. */
  report(event: DriverEvent): void {
    this.#sink.event(event);
  }

  /** Reports that the latest turn started. */
  started(): void {
    const turn = this.turns.at(-1);
    if (turn === undefined) {
      throw new Error("No turn was started.");
    }
    this.report({ type: "turn.started", promptId: turn.promptId });
  }

  /** Reports an answer starting, named `key`, empty, for text to stream into. */
  startsText(key: string): void {
    const item: ItemBody = { kind: "assistant_text", payload: { text: "" } };
    this.report({ type: "item.started", key, item });
  }

  stopSubagent(key: string): void {
    this.subagentsStopped.push(key);
  }

  finished(outcome: Outcome = "completed"): void {
    this.report({ type: "turn.finished", outcome, failure: null, usage: null });
  }

  ask(payload: RequestPayload, bySubagent = false): Asked {
    const controller = new AbortController();
    return {
      answer: this.#sink.ask(payload, controller.signal, bySubagent),
      withdraw: () => {
        controller.abort();
      },
    };
  }

  /** Calls the progress tool with `input`, as an agent does. */
  async plan(input: unknown): Promise<PlanAnswer> {
    return await this.#sink.plan.update(input);
  }
}
