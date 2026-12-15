import { Code, ConnectError } from "@connectrpc/connect";

import { Failure_Code, FailureSchema } from "../gen/koyo/chat/v1/records_pb";
import { log } from "../log";
import { type ErrorCode, HostError } from "../protocol/errors";

/** Each refusal's gRPC code, and the code its `Failure` says. */
const REFUSALS: Readonly<Record<ErrorCode, readonly [Code, Failure_Code]>> = {
  bad_request: [Code.InvalidArgument, Failure_Code.BAD_REQUEST],
  unknown_method: [Code.Unimplemented, Failure_Code.UNSPECIFIED],
  not_allowed: [Code.PermissionDenied, Failure_Code.NOT_ALLOWED],
  thread_not_found: [Code.NotFound, Failure_Code.THREAD_NOT_FOUND],
  run_not_found: [Code.NotFound, Failure_Code.RUN_NOT_FOUND],
  request_not_found: [Code.NotFound, Failure_Code.REQUEST_NOT_FOUND],
  not_found: [Code.NotFound, Failure_Code.NOT_FOUND],
  conflict: [Code.AlreadyExists, Failure_Code.CONFLICT],
  provider_unavailable: [Code.FailedPrecondition, Failure_Code.PROVIDER_UNAVAILABLE],
  app_not_running: [Code.FailedPrecondition, Failure_Code.APP_NOT_RUNNING],
  internal: [Code.Internal, Failure_Code.INTERNAL],
};

/**
 * What a call that failed with `error` is answered: a refusal of the host's as its status, with
 * its `Failure` among the details; a status already made as it is; anything else the host's own
 * failure, which its log says, as `INTERNAL`.
 */
export function refused(error: unknown, call: string): ConnectError {
  if (error instanceof ConnectError) {
    return error;
  }
  if (error instanceof HostError) {
    const [code, failure] = REFUSALS[error.code];
    const detail = { desc: FailureSchema, value: { code: failure, retryable: error.retryable } };
    return new ConnectError(error.message, code, undefined, [detail]);
  }
  log.error(`${call} failed`, error);
  const failure = { code: Failure_Code.INTERNAL, retryable: false };
  return new ConnectError(
    "The host failed; its log says why.",
    Code.Internal,
    undefined,
    [{ desc: FailureSchema, value: failure }],
  );
}
