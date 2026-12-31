import { randomUUID, type UUID } from "node:crypto";

import { planFromEntries } from "../../src/progress/entries";
import { updatePlan } from "../../src/progress/tool";
import type { Plan, RequestPayload, Response } from "../../src/protocol/model";
import type {
  DriverEvent,
  PlanAnswer,
  PlanSink,
  SessionSink,
  TurnInput,
} from "../../src/providers/provider";

/** The environment a CLI on the test bench runs in. */
export const ENV = { PATH: "/usr/bin:/bin", HOME: "/Users/dev" };

/** The `events` of `type`, in order. */
export function ofType<T extends DriverEvent["type"]>(
  events: readonly DriverEvent[],
  type: T,
): Extract<DriverEvent, { type: T }>[] {
  return events.flatMap((event) => (isType(event, type) ? [event] : []));
}

function isType<T extends DriverEvent["type"]>(
  event: DriverEvent,
  type: T,
): event is Extract<DriverEvent, { type: T }> {
  return event.type === type;
}

/** A question the driver put to the person, and how to answer it. */
export interface Asked {
  readonly payload: RequestPayload;
  readonly signal: AbortSignal;
  readonly bySubagent: boolean;
  readonly answer: (response: Response) => void;
}

/** What a session reported, the questions it's waiting on, and the plan its calls keep. */
export class Sink implements SessionSink {
  readonly events: DriverEvent[] = [];
  readonly asked: Asked[] = [];
  /** The inputs of the progress tool's calls, in order. */
  readonly planned: unknown[] = [];
  readonly #finished = Promise.withResolvers<undefined>();
  #plan: Plan | null = null;

  readonly plan: PlanSink = {
    update: async (input: unknown): Promise<PlanAnswer> => {
      this.planned.push(input);
      const used = updatePlan(this.#plan, input, new Date().toISOString());
      if (!used.refused) {
        this.#plan = used.plan;
      }
      return await Promise.resolve(used);
    },
    sync: (entries) => {
      this.#plan = planFromEntries(this.#plan, entries, new Date().toISOString());
    },
    current: () => this.#plan,
  };

  /** Resolves once a turn has finished. */
  get finished(): Promise<undefined> {
    return this.#finished.promise;
  }

  readonly event = (event: DriverEvent): void => {
    this.events.push(event);
    if (event.type === "turn.finished") {
      this.#finished.resolve(undefined);
    }
  };

  readonly ask = async (
    payload: RequestPayload,
    signal: AbortSignal,
    bySubagent: boolean,
  ): Promise<Response> => {
    const answer = Promise.withResolvers<Response>();
    const onAbort = (): void => {
      answer.reject(new Error("The request was aborted."));
    };
    if (signal.aborted) {
      throw new Error("The request was aborted.");
    }
    signal.addEventListener("abort", onAbort, { once: true });
    this.asked.push({
      payload,
      signal,
      bySubagent,
      answer: (response) => {
        signal.removeEventListener("abort", onAbort);
        answer.resolve(response);
      },
    });
    return await answer.promise;
  };

  /** The events of `type`, in order. */
  of<T extends DriverEvent["type"]>(type: T): Extract<DriverEvent, { type: T }>[] {
    return ofType(this.events, type);
  }

  /** The event types, in order, without the usage reports. */
  types(): string[] {
    return this.events.map((event) => event.type).filter((type) => type !== "usage");
  }
}

/** A plain prompt of `text`, as the actor gives a session one. */
export function turnOf(text: string, promptId: UUID = randomUUID()): TurnInput {
  return { promptId, text, attachments: [], compact: false };
}
