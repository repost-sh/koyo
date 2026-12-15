import type { HandlerContext, ServiceImpl } from "@connectrpc/connect";

import type * as pb from "../gen/koyo/chat/v1/cli_pb";
import { HostError } from "../protocol/errors";
import { CliChatId } from "../protocol/ids";
import { acted, type Served } from "./calls";
import { id, readJson } from "./convert/values";
import { caller, session } from "./served";
import type { Session } from "./sessions";

const APPS_ONLY = "Only Koyo's app on a Mac says which chats its windows show.";

/** The CLI chat `chat` names. */
function cliChatOf(chat: string): CliChatId {
  return id(CliChatId, chat, "A CLI chat");
}

/** The window the call `context` is of comes from: a session of Koyo's app's, which it must. */
function windowOf(context: HandlerContext): Session {
  const window = session(context);
  if (window?.kind !== "app") {
    throw new HostError("not_allowed", APPS_ONLY);
  }
  return window;
}

/** `koyo.chat.v1.CliChatService`, as the host serves it. */
export function cliService(served: Served): ServiceImpl<typeof pb.CliChatService> {
  const { cli, containers, showing } = served.host;
  return {
    async launchCliChat({ provider, chat, cwd }) {
      const launch = await cli.launch({ provider, chat: cliChatOf(chat), cwd });
      if (launch.state === "refused") {
        return { launch: { case: "refused", value: launch.message } };
      }
      containers.open(cwd);
      const { program, args, env } = launch;
      return { launch: { case: "ready", value: { program, args, env } } };
    },
    reportCliChat({ provider, chat, event, payload }, context) {
      const asked = cliChatOf(chat);
      const from = caller(context);
      containers.check(asked, from.kind === "container" ? from.name : null);
      return cli.report({ provider, chat: asked, event, payload: readJson(payload) });
    },
    async setUpCli({ provider, on }) {
      await cli.setup({ provider, on });
      return {};
    },
    askCliChat({ chat, text }, context) {
      const asked = cliChatOf(chat);
      acted(served, context, { cliChat: asked });
      cli.ask({ chat: asked, text });
      return {};
    },
    forgetCliChat({ chat }) {
      cli.forget(cliChatOf(chat));
      return {};
    },
    openCliChat({ chat, resume }, context) {
      const window = windowOf(context);
      const shown = { cliChat: cliChatOf(chat) };
      showing.open(shown, window);
      if (!resume) {
        showing.acted(shown, window);
      }
      return {};
    },
    closeCliChat({ chat }, context) {
      showing.close({ cliChat: cliChatOf(chat) }, windowOf(context));
      return {};
    },
  };
}
