/** Why the host refuses a request: the code its client is told. */
export type ErrorCode =
  | "bad_request"
  /** A door's line names no method the host has. */
  | "unknown_method"
  /** What the caller may not ask: a door's method before `hello`, or another session's act. */
  | "not_allowed"
  | "thread_not_found"
  | "run_not_found"
  | "request_not_found"
  | "conflict"
  | "provider_unavailable"
  | "internal"
  /** What a request names isn't there. */
  | "not_found"
  /** No app on a Mac acts for the chat. */
  | "app_not_running";

/** A refusal as a container's door says it on its lines: `retryable` when it's so. */
export interface WireError {
  readonly code: ErrorCode;
  readonly message: string;
  readonly retryable?: boolean;
}

/** How a refusal is told. */
export interface Refusal {
  /** Asking again may go otherwise: the client is told so (`retryable`). */
  readonly retryable?: boolean;
  /**
   * A door's connection ends once it's told, as one that asked for a pipe whose bytes past the
   * request were the pipe's.
   */
  readonly last?: boolean;
}

/** A request the host refuses, with the code its client is told, as `Refusal` says. */
export class HostError extends Error {
  override readonly name = "HostError";
  readonly code: ErrorCode;
  readonly retryable: boolean;
  readonly last: boolean;

  constructor(code: ErrorCode, message: string, refusal: Refusal = {}) {
    super(message);
    this.code = code;
    this.retryable = refusal.retryable ?? false;
    this.last = refusal.last ?? false;
  }
}
