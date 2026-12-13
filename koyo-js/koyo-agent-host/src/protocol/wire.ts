import { z } from "zod";

import manifest from "../../../../koyo-rs/Cargo.toml";
import type { EventName, EventParams } from "./events";
import hostVersion from "./host-version.json";
import { type Method, methods, type Params, type Result } from "./methods";

/**
 * The host's version (docs/chat.md C9): its build's, which `script/daemon-version` keeps beside
 * a fingerprint of the host's sources, so a change a running host must restart for raises it.
 * It's the number in `host-version.json`, which the app is compiled from too
 * (`koyo-rs/koyo-agent/src/protocol/wire.rs`), so an app and the host it carries say the same.
 * It says which build a host is, not whether a client can talk to it: that's `PROTOCOL`'s.
 */
export const HOST_VERSION: number = hostVersion;

/**
 * The protocol's number (docs/remote.md 5.5): it changes when what's on the wire changes, and a
 * client and a host work together when theirs match. A client of another number may only shut
 * the host down. `koyo-rs/koyo-agent/src/protocol/wire.rs` has the same number.
 */
export const PROTOCOL = 5;

/** What the host reads of the Rust workspace's manifest. */
const Manifest = z.object({
  workspace: z.object({ package: z.object({ version: z.string().min(1) }) }),
});

/**
 * The release of Koyo this host came with, as `0.2.0`: the workspace's version, which
 * `script/release-version` sets in its manifest, read from it as the host is built.
 */
export const RELEASE: string = Manifest.parse(manifest).workspace.package.version;

/** The longest line either side accepts. */
export const MAX_LINE_BYTES = 8 * 1024 * 1024;

export const ErrorCode = z.enum([
  "bad_request",
  "unknown_method",
  /** A method before `hello`, or one a client of another protocol may not call. */
  "not_allowed",
  "thread_not_found",
  "run_not_found",
  "request_not_found",
  "conflict",
  "provider_unavailable",
  "internal",
]);
export type ErrorCode = z.infer<typeof ErrorCode>;

export const WireError = z.object({ code: ErrorCode, message: z.string() });
export type WireError = z.infer<typeof WireError>;

/**
 * A request the host refuses, with the code its client is told; `last` when the connection ends
 * once it's told, as one that asked for a pipe whose bytes past the request were the pipe's.
 */
export class HostError extends Error {
  override readonly name = "HostError";
  readonly code: ErrorCode;
  readonly last: boolean;

  constructor(code: ErrorCode, message: string, last = false) {
    super(message);
    this.code = code;
    this.last = last;
  }
}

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

/** Whether the host has a method of this name. */
export function isMethod(name: string): name is Method {
  return Object.hasOwn(methods, name);
}

/** Reads one line from a client; its params are checked when it's handled (`handle`). */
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
 * What the host does for each method, for the client `C` that asked: the answer at once, or
 * the promise of one. An answer had at once is sent at once, before anything a later step
 * tells the client, so the snapshot `threads.open` takes reaches it ahead of what follows.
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

export function errorLine(id: number | null, error: WireError): string {
  return `${JSON.stringify({ id, error })}\n`;
}

export function eventLine<E extends EventName>(event: E, params: EventParams<E>): string {
  return `${JSON.stringify({ event, params })}\n`;
}
