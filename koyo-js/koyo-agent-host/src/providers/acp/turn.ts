import { errorMessage, log } from "../../log";
import type { Failure } from "../../protocol/model";
import { failureOf, type Outcome } from "../provider";
import { classifyAcpFailure, isBrokenCheckpointError } from "./results";
import type { AcpRpc } from "./rpc";
import { type ContentBlock, PromptResult } from "./schema";

/** What a turn's prompts are sent over, known once the session is open. */
export interface PromptWire {
  readonly rpc: AcpRpc;
  readonly sessionId: string;
}

/** Reads a message's blocks, its attachments among them. */
type Read = () => Promise<readonly ContentBlock[]>;

/** How a turn ended: what its `turn.finished` says, but for the usage its session adds. */
export interface TurnEnding {
  readonly outcome: Outcome;
  readonly failure: Failure | null;
  /** The agent's last answer, when the turn ended on one: it carries the usage and meta. */
  readonly result: PromptResult | null;
  /** Whether the agent's saved session broke, so the next turn needs a fresh one. */
  readonly resetSession: boolean;
}

/** What a turn needs of its session. */
export interface TurnDeps {
  readonly providerName: string;
  readonly suspendedUrl: string | null;
  /** How long the agent has to stop the turn once asked. */
  readonly stopMs: number;
  /** The turn's first prompt is about to go to the agent. */
  readonly started: () => void;
  /** The turn was asked to stop and hasn't ended `stopMs` later. */
  readonly overdue: () => void;
  /** Optional provider-specific steer RPC replacing a second concurrent `session/prompt`. */
  readonly sendSteer?: ((wire: PromptWire, blocks: readonly ContentBlock[]) => Promise<void>)
    | undefined;
  /** The turn ended. Called once, before `ended` resolves. */
  readonly ended: (ending: TurnEnding) => void;
}

type Phase =
  /** Its first prompt hasn't gone out: the session opens, or the prompt is being read. */
  | { readonly kind: "opening" }
  /** A prompt went out, so one is left, and steers may join. */
  | { readonly kind: "running"; readonly wire: PromptWire }
  /** The person stopped it: nothing more is sent, and it ends once no prompt is left. */
  | { readonly kind: "stopping" }
  | { readonly kind: "ended" };

const INTERRUPTED: TurnEnding = {
  outcome: "interrupted",
  failure: null,
  result: null,
  resetSession: false,
};

/**
 * One turn over ACP, from the moment it's started to its end: its first prompt and each
 * message steered into it, a `session/prompt` request each.
 *
 * The agent answers every prompt it was sent, in an order that is its own: agy answers the
 * prompt a steer supersedes at once, and the steer's request with the end of the turn. So the
 * turn ends when no prompt of it is left, as the answer that came last says.
 */
export class AcpTurn {
  readonly #deps: TurnDeps;
  readonly #abort = new AbortController();
  readonly #end = Promise.withResolvers<undefined>();
  #phase: Phase = { kind: "opening" };
  /** The prompts taken so far, read and sent one after the other. */
  #order: Promise<void> = Promise.resolve();
  /** Prompts taken that aren't read yet. */
  #reading = 0;
  /** Prompts the agent was sent and hasn't answered. */
  #inFlight = 0;
  /** The answer that came last; none when the turn was stopped before a prompt went out. */
  #last: PromiseSettledResult<PromptResult> | undefined;
  #overdue: Timer | undefined;

  constructor(deps: TurnDeps) {
    this.#deps = deps;
  }

  /** Aborted once the turn is stopped, by the person or because its session gave it up. */
  get signal(): AbortSignal {
    return this.#abort.signal;
  }

  /** Resolves once the turn has ended. */
  get ended(): Promise<undefined> {
    return this.#end.promise;
  }

  /** The prompts being read or awaiting their answer. */
  get #left(): number {
    return this.#reading + this.#inFlight;
  }

  /**
   * Sends the turn's first prompt over `wire`, read by `read`. A turn stopped by then sends
   * nothing and ends; a prompt that can't be read fails the turn as a failed answer would.
   */
  begin(wire: PromptWire, read: Read): void {
    this.#take(read, (blocks) => {
      if (this.#phase.kind !== "opening") {
        return;
      }
      this.#phase = { kind: "running", wire };
      this.#deps.started();
      this.#request(wire, blocks);
    }, (reason) => {
      this.#last = { status: "rejected", reason };
    });
  }

  /**
   * Adds a message to the turn, sent after the ones taken before it; false when no prompt of
   * the turn is at the agent or it's being stopped, and then nothing is read. A message that
   * can't be read never reaches the agent and leaves the turn as it was.
   */
  steer(read: Read): boolean {
    if (this.#phase.kind !== "running") {
      return false;
    }
    this.#take(read, (blocks) => {
      const phase = this.#phase;
      if (phase.kind !== "running") {
        return;
      }
      if (this.#deps.sendSteer === undefined) {
        this.#request(phase.wire, blocks);
      } else {
        this.#deps.sendSteer(phase.wire, blocks).catch((error: unknown) => {
          log.warn(`${this.#deps.providerName} couldn't steer turn`, error);
        });
      }
    }, (error) => {
      log.warn(`${this.#deps.providerName} couldn't read a steered message`, error);
    });
    return true;
  }

  /**
   * The person stops the turn: the agent is asked to cancel when a prompt awaits its answer,
   * and a prompt still being read is never sent. The turn ends once no prompt is left.
   */
  stop(): void {
    const phase = this.#phase;
    if (phase.kind === "stopping" || phase.kind === "ended") {
      return;
    }
    this.#phase = { kind: "stopping" };
    this.#abort.abort();
    this.#overdue = setTimeout(this.#deps.overdue, this.#deps.stopMs);
    if (phase.kind === "running" && this.#inFlight > 0) {
      phase.wire.rpc.notify("session/cancel", { sessionId: phase.wire.sessionId });
    }
  }

  /**
   * The session gives the turn up, and it ends now: failed with `failure`, or interrupted
   * when there is none or the person had stopped it.
   */
  abandon(failure: Failure | null): void {
    const interrupted = failure === null || this.#phase.kind === "stopping";
    this.#abort.abort();
    this.#finish(interrupted
      ? INTERRUPTED
      : { outcome: "failed", failure, result: null, resetSession: false });
  }

  /**
   * Reads a prompt once the ones taken before it are sent, then hands it to `send`, which
   * sends it unless the turn has moved on; `unreadable` takes the error of a failed read.
   */
  #take(
    read: Read,
    send: (blocks: readonly ContentBlock[]) => void,
    unreadable: (error: unknown) => void,
  ): void {
    this.#reading += 1;
    this.#order = this.#order.then(read).then((blocks) => {
      this.#reading -= 1;
      send(blocks);
      this.#settle();
    }, (error: unknown) => {
      this.#reading -= 1;
      unreadable(error);
      this.#settle();
    });
  }

  #request(wire: PromptWire, blocks: readonly ContentBlock[]): void {
    this.#inFlight += 1;
    const params = { sessionId: wire.sessionId, prompt: blocks };
    wire.rpc.request("session/prompt", params, PromptResult).then((value) => {
      this.#answered({ status: "fulfilled", value });
    }, (error: unknown) => {
      this.#answered({ status: "rejected", reason: error });
    });
  }

  #answered(answer: PromiseSettledResult<PromptResult>): void {
    this.#inFlight -= 1;
    this.#last = answer;
    if (answer.status === "rejected" && this.#left > 0) {
      log.warn(`${this.#deps.providerName} failed a prompt of a turn that goes on`, answer.reason);
    }
    this.#settle();
  }

  /** Ends the turn as its last answer says, once no prompt is left. */
  #settle(): void {
    if (this.#left === 0) {
      this.#finish(endingOf(this.#last, this.#phase.kind === "stopping", this.#deps));
    }
  }

  /** Ends the turn, once: what still arrives for an ended turn changes nothing. */
  #finish(ending: TurnEnding): void {
    if (this.#phase.kind === "ended") {
      return;
    }
    this.#phase = { kind: "ended" };
    clearTimeout(this.#overdue);
    this.#deps.ended(ending);
    this.#end.resolve(undefined);
  }
}

/** How a turn with no prompt left ends, `last` being the answer that came last. */
function endingOf(
  last: PromiseSettledResult<PromptResult> | undefined,
  stopped: boolean,
  names: { readonly providerName: string; readonly suspendedUrl: string | null },
): TurnEnding {
  if (last === undefined) {
    return INTERRUPTED;
  }
  if (last.status === "rejected") {
    return stopped
      ? INTERRUPTED
      : {
          outcome: "failed",
          failure: classifyAcpFailure(last.reason, names),
          result: null,
          resetSession: isBrokenCheckpointError(errorMessage(last.reason)),
        };
  }
  const result = last.value;
  if (stopped || result.stopReason === "cancelled") {
    return { ...INTERRUPTED, result };
  }
  if (result.stopReason === "refusal") {
    const failure = failureOf("api", `${names.providerName} refused the request.`);
    return { outcome: "failed", failure, result, resetSession: false };
  }
  return { outcome: "completed", failure: null, result, resetSession: false };
}
