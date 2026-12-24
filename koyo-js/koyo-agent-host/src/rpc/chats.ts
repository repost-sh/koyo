import { create } from "@bufbuild/protobuf";
import type { HandlerContext, ServiceImpl } from "@connectrpc/connect";

import * as pb from "../gen/koyo/chat/v1/chat_pb";
import { chatViewStatus, reportHere } from "../host";
import { HOST_VERSION, RELEASE } from "../protocol/build";
import type { AnyChat } from "../protocol/chats";
import { HostError } from "../protocol/errors";
import type { ThreadEvent, ThreadsEvent } from "../protocol/events";
import { CliChatId, RunId } from "../protocol/ids";
import { chatOf, type Served, streaming } from "./calls";
import { BRIEF, clientKind, EFFORT, MODE } from "./convert/enums";
import {
  readPreferences,
  wireCatalog,
  wireCliSummary,
  wireProvider,
  wireSummary,
  wireThreadsEvent,
} from "./convert/lists";
import { wireAttachment, wireBeside, wireRows, wireThread } from "./convert/thread";
import { id, orNull } from "./convert/values";
import { ended, Feed } from "./feed";
import { caller, session } from "./served";
import { turnCalls } from "./turns";

/** The chat `GetActingWindow` asks of, which it must name. */
function actingFor(chat: pb.GetActingWindowRequest["chat"]): AnyChat {
  switch (chat.case) {
    case "threadId": {
      return { chat: chatOf(chat.value) };
    }
    case "cliChatId": {
      return { cliChat: id(CliChatId, chat.value, "A CLI chat") };
    }
    case undefined: {
      throw new HostError("bad_request", "The call names no chat.");
    }
  }
}

/** How many changes the session of the call `context` was sent by its follows of the chats. */
function told(context: HandlerContext): bigint {
  return BigInt(session(context)?.told ?? 0);
}

/** `koyo.chat.v1.ChatService`, as the host serves it. */
export function chatService(served: Served): ServiceImpl<typeof pb.ChatService> {
  const { host, sessions } = served;
  const { threads, cli, showing } = host;
  return {
    async* openSession(request, context) {
      const opened = sessions.open(clientKind(request.kind), caller(context));
      opened.onEnd(() => {
        showing.forget(opened);
      });
      try {
        yield { kind: { case: "welcome", value: { session: opened.id } } };
        await ended(streaming(served, context));
      } finally {
        sessions.close(opened);
      }
    },
    getHostStatus(_request, context) {
      const busy = threads.busy() || sessions.others(session(context)) > 0;
      return { release: RELEASE, version: HOST_VERSION, pid: process.pid, busy };
    },
    shutdown() {
      host.shutdown();
      return {};
    },
    setPreferences(request) {
      threads.setPreferences(readPreferences(request.preferences));
      return {};
    },
    reloadMachine() {
      threads.reloadMachine();
      return {};
    },
    getActingWindow({ container, chat }) {
      const key = host.containers.actingDevice(container, actingFor(chat));
      return { device: Buffer.from(key, "hex") };
    },
    async listProviders({ refresh }) {
      const providers = await Promise.all(host.providers.map(async (provider) => {
        const [status, own] = await Promise.all([provider.status(refresh), cli.status(provider)]);
        const report = reportHere(status, host.onHost);
        return wireProvider({ ...report, chatView: chatViewStatus(provider.chatView), cli: own });
      }));
      return { providers };
    },
    async getCatalog({ provider, cwd, commands }) {
      const catalog = await threads.hosted(orNull(provider)).chatView.catalog(cwd, commands);
      const defaultMode = threads.config.defaultMode ?? catalog.defaultMode;
      return { catalog: wireCatalog({ ...catalog, defaultMode }) };
    },
    async* followThreads(_request, context) {
      const feed = new Feed<{ readonly event: ThreadsEvent }>(streaming(served, context));
      const following = session(context);
      const watcher = {
        tell: (event: ThreadsEvent) => {
          feed.push({ event });
          if (following !== undefined) {
            following.told += 1;
          }
        },
      };
      try {
        const now = create(pb.ThreadsSchema, {
          summaries: threads.watch(watcher).map(wireSummary),
          cliChats: cli.summaries().map(wireCliSummary),
          held: threads.holds.held(),
        });
        yield { kind: { case: "threads", value: now } };
        for await (const { event } of feed) {
          yield { kind: { case: "event", value: wireThreadsEvent(event) } };
        }
      } finally {
        threads.unwatch(watcher);
      }
    },
    createThread(request, context) {
      const thread = threads.create({
        cwd: request.cwd,
        provider: orNull(request.provider),
        model: orNull(request.model),
        effort: EFFORT.readOrNone(request.effort, "An effort"),
        fast: request.fast,
        permission: MODE.readOrNone(request.permission, "A mode"),
        plan: request.plan,
        brief: BRIEF.readOrNone(request.brief, "A brief"),
      });
      return { thread: wireThread(thread), told: told(context) };
    },
    async* openThread(request, context) {
      const threadId = chatOf(request.threadId);
      const actor = threads.actor(threadId);
      const feed = new Feed<{ readonly event: ThreadEvent }>(streaming(served, context));
      const subscriber = {
        tell: (event: ThreadEvent) => {
          feed.push({ event });
        },
      };
      const since = request.sinceSeq === undefined ? null : Number(request.sinceSeq);
      const window = session(context);
      try {
        const { thread, beside, ...rows } = actor.open(subscriber, since);
        if (window !== undefined) {
          showing.open({ chat: threadId }, window);
        }
        const snapshot = {
          thread: wireThread(thread),
          beside: wireBeside(beside),
          rows: wireRows(rows),
        };
        yield { kind: { case: "snapshot", value: snapshot } };
        for await (const { event } of feed) {
          yield { kind: threadEventKind(event) };
        }
      } finally {
        actor.close(subscriber);
        if (window !== undefined) {
          showing.close({ chat: threadId }, window);
        }
      }
    },
    getThreadHistory({ threadId, before, runs }) {
      const from = before === undefined ? null : id(RunId, before, "A turn");
      const page = threads.actor(chatOf(threadId)).history(from, runs);
      return { rows: wireRows(page) };
    },
    listThreadPictures({ threadId }) {
      return { pictures: threads.pictures(chatOf(threadId)).map(wireAttachment) };
    },
    ...turnCalls(served),
  };
}

/** A change to an open chat, as `OpenThread` tells it. */
function threadEventKind(event: ThreadEvent): pb.OpenThreadResponse["kind"] {
  switch (event.kind) {
    case "changed": {
      const { seq, thread, rows } = event;
      const value = create(pb.ThreadChangeSchema, {
        seq: BigInt(seq),
        thread: thread === null ? undefined : wireThread(thread),
        rows: wireRows(rows),
      });
      return { case: "changed", value };
    }
    case "beside": {
      return { case: "beside", value: wireBeside(event.beside) };
    }
    case "appended": {
      const value = create(pb.AppendedSchema, { itemId: event.itemId, text: event.text });
      return { case: "appended", value };
    }
  }
}
