import { z } from "zod";

import { type Method, methods, type Params, type Result } from "./door";
import { type ErrorCode, HostError, type WireError } from "./errors";

/**
 * The protocol a container's door speaks (docs/remote.md 5.5): it changes when what's on its
 * lines changes, and a client and a door work together when theirs match.
 * `koyo-rs/koyo-chat-api/src/door.rs` has the same number.
 */
export const PROTOCOL = 6;

/** The longest line either side accepts. */
export const MAX_LINE_BYTES = 8 * 1024 * 1024;

const Envelope = z.object({
  id: z.int().nonnegative(),
  method: z.string(),
  params: z.unknown(),
});

interface RequestLine {
  readonly kind: "request";
  readonly id: number;
  readonly method: Method;
  readonly params: unknown;
}

interface InvalidLine {
  readonly kind: "invalid";
  readonly id: number | null;
  readonly error: WireError;
}

/** A line read: the request it holds, or why it holds none. */
export type Inbound = RequestLine | InvalidLine;

/** Whether a door has a method of this name. */
export function isMethod(name: string): name is Method {
  return Object.hasOwn(methods, name);
}

/** Reads one line from a door's client; its params are checked when it's handled (`handle`). */
export function readLine(line: string): Inbound {
  let json: unknown;
  try {
    json = JSON.parse(line);
  } catch {
    return invalid(null, "bad_request", "The line isn't JSON.");
  }
  const envelope = Envelope.safeParse(json);
  if (!envelope.success) {
    return invalid(null, "bad_request", "A request needs an `id`, a `method` and `params`.");
  }
  const { id, method, params } = envelope.data;
  return isMethod(method)
    ? { kind: "request", id, method, params }
    : invalid(id, "unknown_method", `There is no method \`${method}\`.`);
}

function invalid(id: number | null, code: ErrorCode, message: string): Inbound {
  return { kind: "invalid", id, error: { code, message } };
}

/**
 * What a door does for each method, for the client `C` that asked: the answer at once, or the
 * promise of one.
 */
export type Handlers<C> = {
  readonly [M in Method]: (params: Params<M>, client: C) => Result<M> | Promise<Result<M>>;
};

type Specs = { readonly [M in Method]: { readonly params: z.ZodType<Params<M>> } };
const specs: Specs = methods;

/** Checks `params` against `method`'s shape and runs its handler. */
export function handle<M extends Method, C>(
  handlers: Handlers<C>,
  method: M,
  params: unknown,
  client: C,
): Result<M> | Promise<Result<M>> {
  const parsed = specs[method].params.safeParse(params);
  if (!parsed.success) {
    throw new HostError("bad_request", `Bad params for \`${method}\`: ${parsed.error.message}`);
  }
  const handler: Handlers<C>[M] = handlers[method];
  return handler(parsed.data, client);
}

export function resultLine(id: number, result: unknown): string {
  return `${JSON.stringify({ id, result })}\n`;
}

/** The refusal of request `id`, `retryable` written only when it's so. */
export function errorLine(id: number | null, { code, message, retryable }: WireError): string {
  const error = retryable === true ? { code, message, retryable } : { code, message };
  return `${JSON.stringify({ id, error })}\n`;
}
