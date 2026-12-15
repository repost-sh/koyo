import { create } from "@bufbuild/protobuf";

import * as pb from "../../gen/koyo/chat/v1/moves_pb";
import { HostError } from "../../protocol/errors";
import { CliChatId, ThreadId } from "../../protocol/ids";
import type { Handed } from "../../protocol/moves";
import { readRows, readThread, wireRows, wireThread } from "./thread";
import { base64, bytes, given, id, orNone, orNull } from "./values";

/** A piece of a worktree's chats, as the wire has it. */
export function wireHanded(piece: Handed): pb.Handed {
  switch (piece.kind) {
    case "thread": {
      const value = { thread: wireThread(piece.thread), head: BigInt(piece.head) };
      return create(pb.HandedSchema, { kind: { case: "thread", value } });
    }
    case "rows": {
      const value = { threadId: piece.threadId, rows: wireRows(piece) };
      return create(pb.HandedSchema, { kind: { case: "rows", value } });
    }
    case "cli": {
      const value = {
        chat: piece.chat,
        provider: piece.provider,
        conversation: orNone(piece.conversation),
      };
      return create(pb.HandedSchema, { kind: { case: "cli", value } });
    }
    case "attachment": {
      const value = { file: piece.file, offset: BigInt(piece.offset), data: bytes(piece.data) };
      return create(pb.HandedSchema, { kind: { case: "attachment", value } });
    }
    case "conversation": {
      const value = {
        provider: piece.provider,
        id: piece.id,
        path: piece.path,
        offset: BigInt(piece.offset),
        data: bytes(piece.data),
      };
      return create(pb.HandedSchema, { kind: { case: "conversation", value } });
    }
  }
}

/** A piece of a worktree's chats the wire carries, as another host handed it over. */
export function readHanded(wire: pb.Handed | undefined): Handed {
  const { kind } = given(wire, "A piece");
  switch (kind.case) {
    case "thread": {
      const thread = readThread(given(kind.value.thread, "A piece's chat"));
      return { kind: "thread", thread, head: Number(kind.value.head) };
    }
    case "rows": {
      const threadId = id(ThreadId, kind.value.threadId, "A piece's chat");
      return { kind: "rows", threadId, ...readRows(kind.value.rows) };
    }
    case "cli": {
      const { chat, provider, conversation } = kind.value;
      return {
        kind: "cli",
        chat: id(CliChatId, chat, "A CLI chat"),
        provider,
        conversation: orNull(conversation),
      };
    }
    case "attachment": {
      const { file, offset, data } = kind.value;
      return { kind: "attachment", file, offset: Number(offset), data: base64(data) };
    }
    case "conversation": {
      const { value } = kind;
      return {
        kind: "conversation",
        provider: value.provider,
        id: value.id,
        path: value.path,
        offset: Number(value.offset),
        data: base64(value.data),
      };
    }
    case undefined: {
      throw new HostError("bad_request", "A piece is of a kind this host doesn't know.");
    }
  }
}
