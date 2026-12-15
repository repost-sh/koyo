/** Why the host refuses a request: the code its client is told. */
export type ErrorCode =
  | "bad_request"
  /** What the caller may not ask: another session's act, or another container's chat. */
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

/** How a refusal is told. */
export interface Refusal {
  /** Asking again may go otherwise: the client is told so (`retryable`). */
  readonly retryable?: boolean;
}

/** A request the host refuses, with the code its client is told, as `Refusal` says. */
export class HostError extends Error {
  override readonly name = "HostError";
  readonly code: ErrorCode;
  readonly retryable: boolean;

  constructor(code: ErrorCode, message: string, refusal: Refusal = {}) {
    super(message);
    this.code = code;
    this.retryable = refusal.retryable ?? false;
  }
}
