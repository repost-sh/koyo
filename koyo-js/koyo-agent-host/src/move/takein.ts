import { join } from "node:path";

import type { Arrival } from "../protocol/arrival";
import { HostError } from "../protocol/errors";
import type { Thread } from "../protocol/model";
import type { Handed } from "../protocol/moves";
import { isPlainName, writeBytes } from "../threads/attachments";
import type { Kept } from "./handover";

/** Where a host keeps its chats, which it takes chats in to. */
export interface Taker extends Kept {
  /** Tells the clients that watch threads what lists show of a thread now stored. */
  readonly announce: (thread: Thread) => void;
}

/**
 * Writes `piece` of the chats arriving in `arrival.to.folder` as it comes (docs/hosts.md 4.3,
 * step 8): a thread keeps its id and lives in that folder from now on, remembering the one it
 * left; a chat this host has already is refused, as is a row of a thread that isn't arriving
 * there or a file that isn't a conversation's. A conversation's file is written in the folder's
 * place, where its provider finds it there (docs/cloud.md 5).
 */
export async function takeIn(taker: Taker, arrival: Arrival, piece: Handed): Promise<void> {
  const { store } = taker;
  const cwd = arrival.to.folder;
  switch (piece.kind) {
    case "thread": {
      if (store.thread(piece.thread.id) !== undefined) {
        throw new HostError("conflict", `This host has chat ${piece.thread.id} already.`);
      }
      const thread = arrived(piece.thread, arrival);
      store.takeThread(thread, piece.head);
      taker.announce(thread);
      return;
    }
    case "rows": {
      const thread = store.thread(piece.threadId);
      if (thread?.cwd !== cwd) {
        throw new HostError("conflict", `Chat ${piece.threadId} isn't arriving here.`);
      }
      store.takeRows(thread.id, piece);
      taker.announce(thread);
      return;
    }
    case "cli": {
      if (store.cliChat(piece.chat) !== undefined) {
        throw new HostError("conflict", `This host has chat ${piece.chat} already.`);
      }
      const { chat: id, provider, conversation } = piece;
      store.takeCliChat({ id, provider, conversation }, cwd);
      return;
    }
    case "attachment": {
      if (!isPlainName(piece.file)) {
        throw new HostError("bad_request", `\`${piece.file}\` isn't an attachment's name.`);
      }
      writeBytes(join(taker.attachments, piece.file), piece.offset, piece.data);
      return;
    }
    case "conversation": {
      const conversations = taker.conversations(piece.provider);
      if (conversations?.owns(piece.id, piece.path) !== true) {
        throw new HostError("bad_request", `\`${piece.path}\` isn't a file of that conversation.`);
      }
      const place = taker.places.of(cwd);
      const folder = await conversations.folder(place);
      await place.writeAt(join(folder, piece.path), piece.offset, piece.data);
    }
  }
}

/**
 * `thread` as it lives on in `arrival.to.folder` (docs/hosts.md 5.1): it remembers the folder it
 * leaves, and its agent is told of the move with its next turn, from where it was when it was
 * last told, with every file that came along since; nothing, back where it was then. A
 * subagent's thread takes no turn of a person's, so its agent is told nothing.
 */
export function arrived(thread: Thread, arrival: Arrival): Thread {
  const cwd = arrival.to.folder;
  const folders = [...new Set([...thread.folders, thread.cwd])].filter((each) => each !== cwd);
  const told = thread.arrival;
  const move = told === null
    ? arrival
    : { from: told.from, to: arrival.to, files: [...new Set([...told.files, ...arrival.files])] };
  const tells = thread.parent === null && !Bun.deepEquals(move.from, move.to);
  return { ...thread, cwd, folders, arrival: tells ? move : null };
}
