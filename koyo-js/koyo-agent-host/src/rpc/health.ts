import type { ServiceImpl } from "@connectrpc/connect";

import {
  type Health,
  HealthCheckResponse_ServingStatus as Serving,
} from "../gen/grpc/health/v1/health_pb";
import { HostError } from "../protocol/errors";
import { type Served, streaming } from "./calls";
import { ended } from "./feed";

/** What the host serves, each `SERVING` while it does: the whole of it by `""`. */
const SERVED: ReadonlySet<string> = new Set([
  "",
  "koyo.chat.v1.ChatService",
  "koyo.chat.v1.CliChatService",
  "koyo.chat.v1.MoveService",
]);

/** gRPC's health service (`grpc.health.v1`): the host serves what it serves while it runs. */
export function healthService(served: Served): ServiceImpl<typeof Health> {
  return {
    check({ service }) {
      if (!SERVED.has(service)) {
        throw new HostError("not_found", `This host doesn't serve ${service}.`);
      }
      return { status: Serving.SERVING };
    },
    async* watch({ service }, context) {
      yield { status: SERVED.has(service) ? Serving.SERVING : Serving.SERVICE_UNKNOWN };
      await ended(streaming(served, context));
    },
  };
}
