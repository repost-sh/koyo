import { create } from "@bufbuild/protobuf";

import * as pb from "../../gen/koyo/chat/v1/records_pb";
import { HostError } from "../../protocol/errors";
import { ItemId, MessageId, RequestId, RunId, ThreadId } from "../../protocol/ids";
import type { Item } from "../../protocol/model";
import {
  COMPACTION_TRIGGER,
  DELIVERED,
  ITEM_STATUS,
  NOTICE_LEVEL,
  TODO_STATUS,
  TOOL_FAMILY,
} from "./enums";
import { readAttachment, wireAttachment } from "./thread";
import { id, json, orNone, orNull, readJson } from "./values";

/** A row's body as the wire has it. */
function wireBody(item: Item): pb.Item["body"] {
  switch (item.kind) {
    case "user_message": {
      const { payload } = item;
      return {
        case: "userMessage",
        value: create(pb.UserMessageSchema, {
          messageId: payload.messageId,
          text: payload.text,
          attachments: payload.attachments.map(wireAttachment),
          delivered: DELIVERED.wire(payload.delivered),
        }),
      };
    }
    case "assistant_text": {
      const { text, images } = item.payload;
      const value = create(pb.TextSchema, { text, images: images?.map(wireAttachment) ?? [] });
      return { case: "assistantText", value };
    }
    case "reasoning": {
      return { case: "reasoning", value: create(pb.TextSchema, item.payload) };
    }
    case "tool": {
      const { payload } = item;
      return {
        case: "tool",
        value: create(pb.ToolSchema, {
          name: payload.name,
          family: TOOL_FAMILY.wire(payload.family),
          label: payload.label,
          input: json(payload.input),
          output: orNone(payload.output),
          exitCode: payload.exitCode === null ? undefined : BigInt(payload.exitCode),
          patch: payload.patch === null
            ? undefined
            : {
                hunks: payload.patch.map((hunk) => ({
                  oldStart: BigInt(hunk.oldStart),
                  oldLines: BigInt(hunk.oldLines),
                  newStart: BigInt(hunk.newStart),
                  newLines: BigInt(hunk.newLines),
                  lines: hunk.lines,
                })),
              },
          files: payload.files,
          server: orNone(payload.server),
          images: payload.images.map(wireAttachment),
        }),
      };
    }
    case "todos": {
      const todos = item.payload.todos.map(({ text, status }) => ({
        text,
        status: TODO_STATUS.wire(status),
      }));
      return { case: "todos", value: create(pb.TodosSchema, { todos }) };
    }
    case "request": {
      return { case: "request", value: create(pb.RequestRefSchema, item.payload) };
    }
    case "subagent": {
      const { payload } = item;
      return {
        case: "subagent",
        value: create(pb.SubagentSchema, {
          description: payload.description,
          agentType: orNone(payload.agentType),
          summary: orNone(payload.summary),
          threadId: orNone(payload.threadId),
          progress: orNone(payload.progress),
          usage: payload.usage === null
            ? undefined
            : { tokens: BigInt(payload.usage.tokens), tools: BigInt(payload.usage.tools) },
          startedAt: orNone(payload.startedAt),
          endedAt: orNone(payload.endedAt),
        }),
      };
    }
    case "compaction": {
      const { payload } = item;
      return {
        case: "compaction",
        value: create(pb.CompactionSchema, {
          trigger: COMPACTION_TRIGGER.wire(payload.trigger),
          before: payload.before === null ? undefined : BigInt(payload.before),
          after: payload.after === null ? undefined : BigInt(payload.after),
        }),
      };
    }
    case "notice": {
      const { level, text } = item.payload;
      return {
        case: "notice",
        value: create(pb.NoticeSchema, { level: NOTICE_LEVEL.wire(level), text }),
      };
    }
  }
}

/** A timeline row as the wire has it. */
export function wireItem(item: Item): pb.Item {
  return create(pb.ItemSchema, {
    id: item.id,
    threadId: item.threadId,
    runId: item.runId,
    ordinal: BigInt(item.ordinal),
    status: ITEM_STATUS.wire(item.status),
    seq: BigInt(item.seq),
    body: wireBody(item),
    at: orNone(item.at),
  });
}

/** A count the wire carries, as the host keeps it; none is `null`. */
function countOrNull(count: bigint | undefined): number | null {
  return count === undefined ? null : Number(count);
}

/** What every row has, whatever its kind. */
type ItemBase = Pick<Item, "id" | "threadId" | "runId" | "ordinal" | "status" | "seq" | "at">;

/** A row the wire carries, of `base`, as its body says. */
function readBody(body: pb.Item["body"], base: ItemBase): Item {
  switch (body.case) {
    case "userMessage": {
      const { value } = body;
      return {
        ...base,
        kind: "user_message",
        payload: {
          messageId: id(MessageId, value.messageId, "A message"),
          text: value.text,
          attachments: value.attachments.map(readAttachment),
          delivered: DELIVERED.read(value.delivered, "How a message went"),
        },
      };
    }
    case "assistantText": {
      const { text, images } = body.value;
      const kept = images.length === 0 ? {} : { images: images.map(readAttachment) };
      return { ...base, kind: "assistant_text", payload: { text, ...kept } };
    }
    case "reasoning": {
      return { ...base, kind: "reasoning", payload: { text: body.value.text } };
    }
    case "tool": {
      const { value } = body;
      return {
        ...base,
        kind: "tool",
        payload: {
          name: value.name,
          family: TOOL_FAMILY.read(value.family, "A tool's family"),
          label: value.label,
          input: readJson(value.input),
          output: orNull(value.output),
          exitCode: countOrNull(value.exitCode),
          patch: value.patch?.hunks.map((hunk) => ({
            oldStart: Number(hunk.oldStart),
            oldLines: Number(hunk.oldLines),
            newStart: Number(hunk.newStart),
            newLines: Number(hunk.newLines),
            lines: hunk.lines,
          })) ?? null,
          files: value.files,
          server: orNull(value.server),
          images: value.images.map(readAttachment),
        },
      };
    }
    case "todos": {
      const todos = body.value.todos.map(({ text, status }) => ({
        text,
        status: TODO_STATUS.read(status, "A thing to do's status"),
      }));
      return { ...base, kind: "todos", payload: { todos } };
    }
    case "request": {
      return {
        ...base,
        kind: "request",
        payload: { requestId: id(RequestId, body.value.requestId, "A request") },
      };
    }
    case "subagent": {
      const { value } = body;
      return {
        ...base,
        kind: "subagent",
        payload: {
          description: value.description,
          agentType: orNull(value.agentType),
          summary: orNull(value.summary),
          threadId: value.threadId === undefined
            ? null
            : id(ThreadId, value.threadId, "A subagent's chat"),
          progress: orNull(value.progress),
          usage: value.usage === undefined
            ? null
            : { tokens: Number(value.usage.tokens), tools: Number(value.usage.tools) },
          startedAt: orNull(value.startedAt),
          endedAt: orNull(value.endedAt),
        },
      };
    }
    case "compaction": {
      const { value } = body;
      return {
        ...base,
        kind: "compaction",
        payload: {
          trigger: COMPACTION_TRIGGER.read(value.trigger, "A compaction's start"),
          before: countOrNull(value.before),
          after: countOrNull(value.after),
        },
      };
    }
    case "notice": {
      const { level, text } = body.value;
      const payload = { level: NOTICE_LEVEL.read(level, "A notice"), text };
      return { ...base, kind: "notice", payload };
    }
    case undefined: {
      throw new HostError("bad_request", "A row is of a kind this host doesn't know.");
    }
  }
}

/** A timeline row the wire carries, as another host handed it over. */
export function readItem(wire: pb.Item): Item {
  const base: ItemBase = {
    id: id(ItemId, wire.id, "A row"),
    threadId: id(ThreadId, wire.threadId, "A row's chat"),
    runId: id(RunId, wire.runId, "A row's turn"),
    ordinal: Number(wire.ordinal),
    status: ITEM_STATUS.read(wire.status, "A row's status"),
    seq: Number(wire.seq),
    at: orNull(wire.at),
  };
  return readBody(wire.body, base);
}
