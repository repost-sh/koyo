import type { ConnectRouter } from "@connectrpc/connect";

import { Health } from "../gen/grpc/health/v1/health_pb";
import { ChatService } from "../gen/koyo/chat/v1/chat_pb";
import { CliChatService } from "../gen/koyo/chat/v1/cli_pb";
import { MoveService } from "../gen/koyo/chat/v1/moves_pb";
import type { Served } from "./calls";
import { chatService } from "./chats";
import { cliService } from "./cli";
import { healthService } from "./health";
import { moveService } from "./moves";

/**
 * The host's services, `koyo.chat.v1`'s and gRPC's health, on a socket of either origin: who may
 * call what of them is decided as each call comes in (`served`).
 */
export function routes(served: Served): (router: ConnectRouter) => void {
  return (router) => {
    router.service(ChatService, chatService(served));
    router.service(CliChatService, cliService(served));
    router.service(MoveService, moveService(served));
    router.service(Health, healthService(served));
  };
}
