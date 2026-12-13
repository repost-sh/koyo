import { z } from "zod";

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
  /** What a request names isn't there: a window pipe that waits, or what the app looked for. */
  "not_found",
  /** No app on a Mac can serve a chat's window pipe: none shows the chat, or none answered. */
  "app_not_running",
  /** The app and the container's process serve different window tools. */
  "daemon_version_mismatch",
]);
export type ErrorCode = z.infer<typeof ErrorCode>;

/** A refusal, as the wire has it: `retryable` when asking again may go otherwise, else left out. */
export const WireError = z.object({
  code: ErrorCode,
  message: z.string(),
  retryable: z.boolean().optional(),
});
export type WireError = z.infer<typeof WireError>;
