import {
  Code,
  ConnectError,
  createContextKey,
  type HandlerContext,
  type Interceptor,
} from "@connectrpc/connect";

import { HostError } from "../protocol/errors";
import { type Caller, callerOf, type Origin } from "./caller";
import { refused } from "./refusals";
import type { Session, Sessions } from "./sessions";

/** Who the call is from, as its socket and its metadata say (`callerOf`). */
const CALLER = createContextKey<Caller>({ kind: "here" }, { description: "the call's caller" });
/** The session the call names, if it names one. */
const SESSION = createContextKey<Session | undefined>(undefined, {
  description: "the call's session",
});

/** What a container's processes may call on its door: their CLI chats' reports, and health. */
const CONTAINERS: ReadonlySet<string> = new Set(["ReportCliChat", "Check", "Watch"]);

/** Who the call `context` is of is from. */
export function caller(context: HandlerContext): Caller {
  return context.values.get(CALLER);
}

/** The session the call `context` is of names, if it names one. */
export function session(context: HandlerContext): Session | undefined {
  return context.values.get(SESSION);
}

/** The session the call `context` is of names, which it must. */
export function sessionNamed(context: HandlerContext): Session {
  const named = session(context);
  if (named === undefined) {
    throw new ConnectError("The call names no session.", Code.FailedPrecondition);
  }
  return named;
}

/**
 * What every call on a socket of `origin` goes through: who it's from is told its handler, and
 * the session it names, which must be open and its caller's (`Sessions.named`). A container may
 * call only what `CONTAINERS` names. A refusal of the host's is answered as its status, with its
 * `Failure`, whether the handler answered at once or was streaming (`refused`).
 */
export function served(origin: Origin, sessions: Sessions): Interceptor {
  return (next) => async (request) => {
    const name = request.method.name;
    try {
      const from = callerOf(origin, request.header);
      if (from.kind === "container" && !CONTAINERS.has(name)) {
        throw new HostError("not_allowed", "A container may call its CLI chats' reports alone.");
      }
      request.contextValues.set(CALLER, from);
      request.contextValues.set(SESSION, sessions.named(request.header, from));
      const response = await next(request);
      return response.stream
        ? { ...response, message: answered(response.message, name) }
        : response;
    } catch (error) {
      throw refused(error, name);
    }
  };
}

/** The messages of a stream that answers `call`, a failure as `refused` says it. */
async function* answered<T>(messages: AsyncIterable<T>, call: string): AsyncIterable<T> {
  try {
    yield* messages;
  } catch (error) {
    throw refused(error, call);
  }
}
