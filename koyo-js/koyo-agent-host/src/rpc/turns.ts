import { randomUUID } from "node:crypto";

import { create } from "@bufbuild/protobuf";
import type { ServiceImpl } from "@connectrpc/connect";

import * as pb from "../gen/koyo/chat/v1/chat_pb";
import { log } from "../log";
import { HostError } from "../protocol/errors";
import { RequestId, RunId } from "../protocol/ids";
import type { ThreadChange } from "../protocol/methods";
import { attachmentPath, checkMessage, readBytes } from "../threads/attachments";
import { acted, chatOf, type Served, told } from "./calls";
import { DELIVERED_AS, DELIVERY, EFFORT, MODE } from "./convert/enums";
import { readResponse } from "./convert/requests";
import {
  readAttachment,
  readPrompt,
  wireAttachment,
  wirePrompt,
  wireThread,
} from "./convert/thread";
import { bytes, countOrNull, id, orNone, orNull } from "./convert/values";

/** The calls of `ChatService` that change a chat, its turns and what it attaches. */
type TurnCalls = Pick<
  ServiceImpl<typeof pb.ChatService>,
  | "updateThread"
  | "setThreadTab"
  | "markThreadRead"
  | "deleteThread"
  | "forkThread"
  | "getFilesBack"
  | "rewindThread"
  | "sendTurn"
  | "stopTurn"
  | "compactThread"
  | "removeQueued"
  | "editQueued"
  | "sendQueuedNow"
  | "resumeQueue"
  | "respondToRequest"
  | "writeAttachment"
  | "readAttachment"
  | "readThumbnails"
>;

/** A change to a chat as `UpdateThread` asks it: what it leaves out stays as it is. */
function change(request: pb.UpdateThreadRequest): ThreadChange {
  const { model, effort, permission, contextWindow } = request;
  return {
    title: request.title,
    model: model === undefined ? undefined : orNull(model.model),
    effort: effort === undefined ? undefined : EFFORT.readOrNone(effort.effort, "An effort"),
    fast: request.fast,
    permission: permission === undefined ? undefined : MODE.readOrNone(permission.mode, "A mode"),
    plan: request.plan,
    contextWindow: contextWindow === undefined
      ? undefined
      : countOrNull(contextWindow.contextWindow),
  };
}

/** A turn of chat `threadId` the call names. */
function runOf(runId: string): RunId {
  return id(RunId, runId, "A turn");
}

export function turnCalls(served: Served): TurnCalls {
  const { threads, uploads } = served.host;
  return {
    updateThread(request, context) {
      const threadId = chatOf(request.threadId);
      acted(served, context, { chat: threadId });
      return { thread: wireThread(threads.actor(threadId).update(change(request))) };
    },
    setThreadTab({ threadId: asked, open }, context) {
      const threadId = chatOf(asked);
      if (open) {
        acted(served, context, { chat: threadId });
      }
      threads.actor(threadId).tab(open);
      return { told: told(context) };
    },
    markThreadRead({ threadId }) {
      const { before, at } = threads.actor(chatOf(threadId)).read();
      return { before: orNone(before), at };
    },
    deleteThread({ threadId }) {
      threads.delete(chatOf(threadId));
      return {};
    },
    async forkThread({ threadId: asked }, context) {
      const thread = await threads.fork(chatOf(asked));
      return { thread: wireThread(thread), told: told(context) };
    },
    async getFilesBack({ threadId: asked, runId }, context) {
      const threadId = chatOf(asked);
      acted(served, context, { chat: threadId });
      const back = await threads.filesBack(threadId, runOf(runId));
      return {
        filesBack: back === null
          ? undefined
          : {
              files: back.files,
              insertions: BigInt(back.insertions),
              deletions: BigInt(back.deletions),
              blocked: back.blocked ?? undefined,
            },
      };
    },
    async rewindThread({ threadId: asked, runId, restoreFiles }, context) {
      const threadId = chatOf(asked);
      acted(served, context, { chat: threadId });
      return { prompt: wirePrompt(await threads.rewind(threadId, runOf(runId), restoreFiles)) };
    },
    sendTurn(request, context) {
      const threadId = chatOf(request.threadId);
      acted(served, context, { chat: threadId });
      const actor = threads.actor(threadId);
      const prompt = readPrompt(request.prompt);
      checkMessage(served.host.attachments, prompt.text, prompt.attachments);
      const sent = actor.send(prompt, DELIVERY.read(request.delivery, "A delivery"));
      return { runId: sent.runId, delivered: DELIVERED_AS.wire(sent.delivered) };
    },
    stopTurn({ threadId: asked, force }, context) {
      const threadId = chatOf(asked);
      acted(served, context, { chat: threadId });
      threads.actor(threadId).stop(force);
      return {};
    },
    compactThread({ threadId: asked }, context) {
      const threadId = chatOf(asked);
      acted(served, context, { chat: threadId });
      return { runId: threads.actor(threadId).compact() };
    },
    removeQueued({ threadId: asked, runId }, context) {
      const threadId = chatOf(asked);
      acted(served, context, { chat: threadId });
      threads.actor(threadId).state.removeQueued(runOf(runId));
      return {};
    },
    editQueued(request, context) {
      const threadId = chatOf(request.threadId);
      acted(served, context, { chat: threadId });
      const actor = threads.actor(threadId);
      const attachments = request.attachments.map(readAttachment);
      checkMessage(served.host.attachments, request.text, attachments);
      actor.state.editQueued(runOf(request.runId), request.text, attachments);
      return {};
    },
    sendQueuedNow({ threadId: asked, runId }, context) {
      const threadId = chatOf(asked);
      acted(served, context, { chat: threadId });
      return { delivered: DELIVERED_AS.wire(threads.actor(threadId).sendNow(runOf(runId))) };
    },
    resumeQueue({ threadId: asked }, context) {
      const threadId = chatOf(asked);
      acted(served, context, { chat: threadId });
      threads.actor(threadId).resume();
      return {};
    },
    respondToRequest(request, context) {
      const threadId = chatOf(request.threadId);
      acted(served, context, { chat: threadId });
      const requestId = id(RequestId, request.requestId, "A request");
      threads.actor(threadId).respond(requestId, readResponse(request.response));
      return {};
    },
    async writeAttachment(pieces) {
      const owner = {};
      const upload = randomUUID();
      let written: pb.WriteAttachmentResponse | undefined;
      try {
        for await (const { data, end } of pieces) {
          if (written !== undefined) {
            throw new HostError("bad_request", "A file's last piece was sent already.");
          }
          const named = uploads.write(owner, upload, data, end ?? null);
          if (named !== null) {
            served.host.pictures.prepare(named);
            written = create(pb.WriteAttachmentResponseSchema, {
              attachment: wireAttachment(named),
            });
          }
        }
      } finally {
        uploads.drop(owner);
      }
      if (written === undefined) {
        throw new HostError("bad_request", "The file ended before its last piece.");
      }
      return written;
    },
    async* readAttachment({ file, rendition }) {
      const { attachments, pictures } = served.host;
      const path = rendition === pb.Rendition.SCREEN
        ? await pictures.of(file, "screen")
        : attachmentPath(attachments, file);
      let offset = 0;
      for (;;) {
        const piece = await Promise.resolve(readBytes(path, offset));
        const data = bytes(piece.data);
        yield { data };
        offset += data.length;
        if (piece.end) {
          return;
        }
      }
    },
    async* readThumbnails({ files }) {
      const { pictures } = served.host;
      const made = files.map(async (file) => {
        return await pictures.of(file, "thumbnail").catch((error: unknown) => {
          log.info(`A picture asked for has no small copy: ${file}`, error);
          return null;
        });
      });
      for (const [at, file] of files.entries()) {
        const path = await made[at] ?? null;
        if (path !== null) {
          yield { file, data: await Bun.file(path).bytes() };
        }
      }
    },
  };
}
