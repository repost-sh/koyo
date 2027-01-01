import { log } from "../log";
import { carriesNote } from "../move/note";
import { type ChecklistEntry, planFromEntries } from "../progress/entries";
import { updatePlan } from "../progress/tool";
import { HostError } from "../protocol/errors";
import type { Subscriber, ThreadEvent } from "../protocol/events";
import type { MessageId, RequestId, RunId } from "../protocol/ids";
import type { Delivered, Rows, ThreadSnapshot } from "../protocol/methods";
import {
  type Attachment, type Beside, type Item, type Mode, NOTHING_BESIDE,
  type Prompt, type Request, type Run, type Thread, type ThreadSummary,
} from "../protocol/model";
import type { DriverEvent, ItemEvent, PlanAnswer } from "../providers/provider";
import type { Change, Store } from "../store/store";
import { picturesShown } from "./answers";
import type { Told } from "./context";
import { kept, spoken } from "./lists";
import {
  lost, moved, notice, orphaned, queuedRun, settled, stopBy, type TimelinePlace, titleFrom,
} from "./records";
import { isLive, isSettled, summary, unheld } from "./rules";
import { LiveTurn } from "./turn";

/** What's said of a turn or its session that only its rows or limits follow. */
type Heard =
  | ItemEvent
  | Extract<DriverEvent, { type: "session.ready" | "turn.started" | "usage" | "limits" }>;

/** How many runs a first open sends (4.3.2). */
const OPEN_RUNS = 30;

export class ThreadState {
  /** Whether the chat is going back to an earlier message, which holds off what would start. */
  goingBack = false;
  readonly #store: Store;
  readonly #told: Told;
  #thread: Thread;
  /** What the agent runs beside its turn, which is its session's, so nothing's kept of it. */
  #beside = NOTHING_BESIDE;
  /** The runs not yet settled, oldest first: the live one, if any, and the queue. */
  #unsettled: readonly Run[];
  /** The latest run that ran and ended. */
  #ended: Run | undefined;
  /** The requests that wait for the person, oldest first. */
  #pending: readonly Request[];
  /** What was said last, where, and as lists show it (`opening`). */
  #said: { readonly ordinal: number; readonly opening: string | null } | null;
  #ordinal: number;
  /** The mode the provider said its session runs in, for a chat that names none. */
  #mode: Mode | null = null;
  /** The summary watchers were last told. */
  #shown: ThreadSummary | undefined;
  readonly #subscribers = new Set<Subscriber>();
  /** The turn a session works on, whose items are newer here than in the store. */
  #turn: LiveTurn | undefined;

  constructor(store: Store, thread: Thread, told: Told) {
    this.#store = store;
    this.#told = told;
    this.#thread = thread;
    const state = store.state(thread.id);
    this.#unsettled = state.unsettled;
    this.#ended = state.ended;
    this.#pending = state.pending;
    this.#said = spoken(store.said(thread.id));
    this.#ordinal = store.nextOrdinal(thread.id);
  }

  get thread(): Thread {
    return this.#thread;
  }

  get mode(): Mode | null {
    return this.#mode;
  }

  get pending(): readonly Request[] {
    return this.#pending;
  }

  get turn(): LiveTurn | undefined {
    return this.#turn;
  }

  /** Starts the turn of `run`, which ends with the commit that settles the run. */
  startTurn(run: Run): LiveTurn {
    const turn = new LiveTurn(run.id, this.#told.pictures, (item) => {
      this.#store.keepText(item);
    });
    this.#turn = turn;
    return turn;
  }

  summary(): ThreadSummary {
    const state = { unsettled: this.#unsettled, ended: this.#ended, pending: this.#pending };
    return summary(this.#thread, state, this.#said?.opening ?? null, this.#beside);
  }

  live(): Run | undefined {
    return this.#unsettled.find(isLive);
  }

  /** The run a thread is on, or was on last. */
  latest(): Run | undefined {
    return this.live() ?? this.#ended;
  }

  /** A new run of `prompt`, unless the chat's going back or a move holds it. */
  queue(prompt: Prompt, at: string): Run {
    if (this.goingBack) {
      throw new HostError("conflict", "The chat is going back to an earlier message.");
    }
    this.startable();
    return queuedRun(this.#thread, prompt, at);
  }

  /** Refuses what would start a turn while a move holds the thread's chats (docs/hosts.md 4.3). */
  startable(): void {
    this.#told.holds.refuse(this.#thread.cwd);
  }

  /** The run the queue starts next. */
  next(): Run | undefined {
    return this.#unsettled.find((run) => run.status === "queued");
  }

  /** Whether a run is live or the agent runs anything beside it (`docs/chat.md` 4.5.6). */
  atWork(): boolean {
    const { subagents, tasks } = this.#beside;
    return this.live() !== undefined || subagents > 0 || tasks > 0;
  }

  /** What the agent runs beside its turn is now as `change` says. */
  runsBeside(change: Partial<Beside>): void {
    const beside = { ...this.#beside, ...change };
    if (!Bun.deepEquals(beside, this.#beside)) {
      this.#beside = beside;
      this.broadcast({ kind: "beside", beside });
      this.#summarize();
    }
  }

  /** The session went, and what ran in it beside its turn: its subagents and their `requests`,
   * released, and its tasks. */
  sessionGone(requests: readonly Request[]): void {
    if (requests.length > 0) {
      this.commit({ requests });
    }
    this.runsBeside(NOTHING_BESIDE);
  }

  /** Clears the saved provider session id so the next turn starts a fresh native session. */
  resetSession(): void {
    if (this.#thread.sessionId !== null) {
      this.commit({ thread: { ...this.#thread, sessionId: null } });
    }
  }

  /** Notes whether a tab shows the thread, which is no work on it. */
  setTabOpen(open: boolean): void {
    if (this.#thread.tabOpen !== open) {
      this.commit({ thread: { ...this.#thread, tabOpen: open } });
    }
  }

  /** The thread with its queue held, when something is queued and it isn't yet. */
  holding(): Thread | null {
    const nothingToHold = this.#thread.queueHeld || this.next() === undefined;
    return nothingToHold ? null : { ...this.#thread, queueHeld: true };
  }

  /** Run `runId` and those after it, or why there's no going back to it. */
  fromRun(runId: RunId): readonly [Run, ...Run[]] {
    const [run, ...after] = this.#store.runsFrom(this.#thread.id, runId);
    if (run?.id !== runId) {
      throw new HostError("run_not_found", "The chat has no such message.");
    }
    return [run, ...after];
  }

  /** Takes queued run `runId` out of the queue. */
  removeQueued(runId: RunId): void {
    this.commit({ runs: [moved(this.queued(runId), "removed")] });
  }

  /** Queued run `runId` says `text` now, with `attachments`. */
  editQueued(runId: RunId, text: string, attachments: Attachment[]): void {
    const run = this.queued(runId);
    this.commit({ runs: [{ ...run, prompt: { ...run.prompt, text, attachments } }] });
  }

  /** The queued run `runId`, or why there's none to change. */
  queued(runId: RunId): Run {
    const run = this.#unsettled.find((each) => each.id === runId);
    if (run?.status === "queued") {
      return run;
    }
    if (this.#store.run(this.#thread.id, runId) === undefined) {
      throw new HostError("run_not_found", "The chat has no such message.");
    }
    throw new HostError("conflict", "That message isn't queued anymore.");
  }

  /** The pending request `requestId`, or why there's none to answer. */
  pendingRequest(requestId: RequestId): Request {
    const request = this.#pending.find((each) => each.id === requestId);
    if (request !== undefined) {
      return request;
    }
    if (this.#store.request(this.#thread.id, requestId) === undefined) {
      throw new HostError("request_not_found", "The chat has no such request.");
    }
    throw new HostError("conflict", "The request was settled already.");
  }

  /** What message `messageId` became, when it was sent before (T3 pitfall 11). */
  sent(messageId: MessageId): { runId: RunId; delivered: Delivered } | undefined {
    const id = this.#thread.id;
    const item = this.#store.userMessage(id, messageId);
    if (item?.kind === "user_message") {
      const steered = item.payload.delivered === "steer";
      return { runId: item.runId, delivered: steered ? "steered" : "started" };
    }
    const run = this.#store.runOf(id, messageId);
    return run === undefined ? undefined : { runId: run.id, delivered: "queued" };
  }

  /** The timeline place of the thread's next item, now. */
  place(): TimelinePlace {
    this.#ordinal += 1;
    return { ordinal: this.#ordinal - 1, at: this.#told.now() };
  }

  /** Registers `subscriber` and takes the snapshot it starts from, at once (4.3.4). */
  open(subscriber: Subscriber, sinceSeq: number | null): ThreadSnapshot {
    this.#subscribers.add(subscriber);
    const id = this.#thread.id;
    const rows = sinceSeq === null
      ? this.#store.latest(id, OPEN_RUNS)
      : this.#store.since(id, sinceSeq);
    const items = this.#overlay(rows.items, sinceSeq !== null);
    return { thread: this.#thread, beside: this.#beside, ...rows, items };
  }

  close(subscriber: Subscriber): void {
    this.#subscribers.delete(subscriber);
  }

  /** Lets go of the subscribers and the turn, for a thread being deleted. */
  dispose(): void {
    this.#subscribers.clear();
    this.#turn?.end();
    this.#turn = undefined;
  }

  history(before: RunId | null, runs: number): Rows {
    const { id } = this.#thread;
    const rows = before === null
      ? this.#store.latest(id, runs)
      : this.#store.before(id, before, runs);
    return { ...rows, items: this.#overlay(rows.items, false) };
  }

  /** Writes one step's change, follows it here, and tells subscribers and watchers. */
  commit(change: Partial<Change>): void {
    const unsettled = kept(this.#unsettled, change.runs ?? [], (run) => !isSettled(run));
    const thread = unheld(change.thread ?? this.#thread, unsettled);
    const written = thread === undefined ? change : { ...change, thread };
    const committed = this.#store.commit(this.#thread.id, written);
    this.#thread = committed.thread ?? this.#thread;
    this.#unsettled = kept(this.#unsettled, committed.runs, (run) => !isSettled(run));
    for (const run of committed.runs) {
      const ran = isSettled(run) && run.status !== "removed";
      if (ran && (run.endedAt ?? "") >= (this.#ended?.endedAt ?? "")) {
        this.#ended = run;
      }
    }
    this.#pending = kept(this.#pending, committed.requests, (row) => row.status === "pending");
    for (const item of committed.items) {
      const text = item.kind === "user_message" || item.kind === "assistant_text"
        ? item.payload.text
        : "";
      if (text !== "" && item.ordinal >= (this.#said?.ordinal ?? -1)) {
        this.#said = spoken({ ordinal: item.ordinal, text });
      }
    }
    if (committed.runs.some((run) => run.status === "removed")) {
      const state = this.#store.state(this.#thread.id);
      this.#ended = state.ended;
      this.#pending = state.pending;
      this.#said = spoken(this.#store.said(this.#thread.id));
    }
    const turn = this.#turn;
    turn?.remember(committed.items);
    const ends = (run: Run): boolean => run.id === turn?.runId && isSettled(run);
    if (committed.runs.some(ends)) {
      turn?.end();
      this.#turn = undefined;
    }
    if (this.#subscribers.size > 0) {
      this.broadcast({
        kind: "changed",
        seq: committed.seq,
        thread: committed.thread,
        rows: {
          runs: [...committed.runs],
          items: [...committed.items],
          requests: [...committed.requests],
        },
      });
    }
    this.#summarize();
  }

  /** Tells the threads the thread changed and the watchers what lists show of it, if new. */
  #summarize(): void {
    if (this.#thread.parent === null) {
      const shown = this.summary();
      if (!Bun.deepEquals(shown, this.#shown)) {
        this.#shown = shown;
        this.#told.summarized(shown);
      }
      this.#told.changed(this.#thread);
    }
  }

  /** Applies a provider-generated title while the chat still holds its seed title. */
  applyTitle(raw: string): void {
    const title = titleFrom(raw);
    if (title !== undefined && this.#thread.titleSource === "seed") {
      this.commit({ thread: { ...this.#thread, title, titleSource: "generated" } });
    }
  }

  /** A call of the progress tool at `at`: the chat's plan, which goes out and is kept with it. */
  progress(input: unknown, at: string): PlanAnswer {
    const used = updatePlan(this.#thread.progress, input, at);
    if (!used.refused) {
      this.commit({ thread: { ...this.#thread, progress: used.plan } });
    }
    return used;
  }

  /** Syncs flat checklist `entries` from a provider's native plan onto `thread.progress`. */
  syncPlan(entries: readonly ChecklistEntry[], at: string): void {
    const next = planFromEntries(this.#thread.progress, entries, at);
    if (!Bun.deepEquals(next, this.#thread.progress)) {
      this.commit({ thread: { ...this.#thread, progress: next } });
    }
  }

  /** Stores updated swarm, artifact, or orchestrator state on the thread if it changed. */
  patchThread(patch: Partial<Pick<Thread, "swarm" | "artifacts" | "orchestrator">>): void {
    const cur = this.#thread;
    const changed = (patch.swarm !== undefined && !Bun.deepEquals(patch.swarm, cur.swarm))
      || (patch.artifacts !== undefined && !Bun.deepEquals(patch.artifacts, cur.artifacts))
      || (patch.orchestrator !== undefined
        && !Bun.deepEquals(patch.orchestrator, cur.orchestrator));
    if (changed) {
      this.commit({ thread: { ...cur, ...patch } });
    }
  }

  /** What's said of a session, its account limits, or a running turn's rows. */
  heard(event: Heard): void {
    if (event.type === "limits") {
      this.#told.limited(event.limits);
      return;
    }
    if (event.type === "session.ready") {
      this.#sessionReady(event);
      return;
    }
    const live = this.live();
    const turn = this.#turn;
    if (live === undefined || turn === undefined) {
      return;
    }
    switch (event.type) {
      case "turn.started": {
        if (live.status === "starting" && event.promptId === turn.runId) {
          this.commit({ thread: this.#started(live), runs: [moved(live, "running")] });
        }
        return;
      }
      case "usage": {
        this.commit({ runs: [{ ...live, usage: event.usage }] });
        return;
      }
      case "item.started":
      case "item.updated": {
        const item = turn.seen(event, live, () => this.place());
        this.commit({ items: [item] });
        this.#picture(item, turn);
        return;
      }
      case "item.appended": {
        const grown = turn.append(event.key, event.text);
        if (grown !== undefined) {
          this.broadcast({ kind: "appended", itemId: grown.id, text: event.text });
        }
        return;
      }
      case "notice": {
        this.commit({ items: [notice(live, this.place(), event.level, event.text)] });
      }
    }
  }

  /** Keeps the pictures `item` shows once the answer is complete, before files disappear. */
  #picture(item: Item, turn: LiveTurn): void {
    if (item.kind !== "assistant_text" || item.status !== "completed") {
      return;
    }
    const { text } = item.payload;
    if (turn.pictured.get(item.id) === text) {
      return;
    }
    turn.pictured.set(item.id, text);
    picturesShown(this.#told.place, this.#thread.cwd, text).then((shown) => {
      const stands = turn.pictured.get(item.id) === text
        && this.#store.thread(this.#thread.id) !== undefined;
      if (stands && shown.length > 0) {
        const images = shown.map(({ sources, title, name, mime, bytes }) => {
          const picture = { ...this.#told.pictures.keep(name, mime, bytes), sources: [...sources] };
          return title === undefined ? picture : { ...picture, title };
        });
        this.commit({ items: [{ ...item, payload: { text, images } }] });
      }
    }, (error: unknown) => {
      log.error("An answer's pictures couldn't be kept", error);
    });
  }

  /** The thread as `live` starting leaves it, clearing `resumeAt` and `arrival` once consumed. */
  #started(live: Run): Thread | null {
    const { resumeAt, arrival } = this.#thread;
    const told = arrival !== null && carriesNote(live.prompt.text);
    return resumeAt === null && !told
      ? null
      : { ...this.#thread, resumeAt: null, arrival: told ? null : arrival };
  }

  #sessionReady(event: Extract<DriverEvent, { type: "session.ready" }>): void {
    this.#mode = event.mode;
    const { sessionId } = event;
    const hasSession = sessionId !== undefined && sessionId !== ""
      && sessionId !== this.#thread.sessionId;
    const thread = hasSession ? { ...this.#thread, sessionId } : null;
    const live = this.live();
    let runs: Run[] = [];
    if (live !== undefined) {
      const permission = live.permission ?? event.mode;
      const model = live.model ?? event.model;
      if (permission !== live.permission || model !== live.model) {
        runs = [{ ...live, permission, model }];
      }
    }
    if (thread !== null || runs.length > 0) {
      this.commit({ thread, runs });
    }
  }

  /** Settles what a host that stopped left live (4.1, startup recovery). */
  recover(at: string): void {
    const runs = this.#unsettled.filter(isLive).map((run) => {
      const stop = run.stop ?? stopBy("host", at);
      return settled(run, "interrupted", [], { at, stop }).run;
    });
    const items = this.#store.openItems(this.#thread.id).map((item) => lost(item, at));
    const requests = this.#pending.flatMap((request) => orphaned(request, at) ?? []);
    const thread = this.holding();
    if (runs.length > 0 || items.length > 0 || requests.length > 0 || thread !== null) {
      this.commit({ thread, runs, items, requests });
    }
  }

  broadcast(event: ThreadEvent): void {
    for (const subscriber of this.#subscribers) {
      subscriber.tell(event);
    }
  }

  #overlay(items: readonly Item[], all: boolean): Item[] {
    return this.#turn?.overlay(items, all) ?? [...items];
  }
}
