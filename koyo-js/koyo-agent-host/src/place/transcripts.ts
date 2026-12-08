import {
  getSessionMessages,
  type SessionMessage,
  type SessionStoreEntry,
} from "@anthropic-ai/claude-agent-sdk";
import { z } from "zod";

import { log } from "../log";
import { parsedJson } from "../providers/shared/files";
import type { Place } from "./place";

/** The longest name Claude gives a folder of conversations before it shortens it. */
const LONGEST = 200;

/** An entry of a transcript, as the SDK takes one from a session store: any with a type. */
const Entry = z.looseObject({ type: z.string() });

/**
 * The name of the folder Claude keeps the conversations of the folder whose real path is `real`
 * in, as the Agent SDK names it: every character but a letter or a digit made `-`, and past 200
 * characters, the first 200 and a hash of the path.
 */
export function projectName(real: string): string {
  const name = real.replaceAll(/[^a-zA-Z0-9]/gu, "-");
  return name.length <= LONGEST
    ? name
    : `${name.slice(0, LONGEST)}-${Math.abs(pathHash(real)).toString(36)}`;
}

/**
 * The SDK's hash of a path it shortens: over its UTF-16 code units, 31 times the hash so far and
 * the unit, wrapped to 32 bits as JavaScript's integer arithmetic wraps it.
 */
function pathHash(path: string): number {
  let hash = 0;
  for (let index = 0; index < path.length; index += 1) {
    hash = Math.imul(Math.imul(hash, 31) + path.charCodeAt(index), 1);
  }
  return hash;
}

/** Whether the conversation's transcript in `place` has a turn in it, which resuming needs. */
export async function hasTurns(place: Place, sessionId: string): Promise<boolean> {
  return (await messages(place, sessionId, 1)).length > 0;
}

/** The ids of the conversation's messages in `place`, in order; none when it can't be read. */
export async function messageIds(place: Place, sessionId: string): Promise<readonly string[]> {
  return (await messages(place, sessionId)).map((message) => message.uuid);
}

/**
 * The messages of conversation `sessionId` of the folder `dir`, at most `limit` of them, as the
 * SDK builds them from `transcript`'s bytes as it does from its own disk, through a session store
 * that loads them (docs/cloud.md 5): none without a transcript.
 */
export async function storedConversation(
  sessionId: string,
  dir: string,
  limit: number | undefined,
  transcript: () => Promise<Buffer | null>,
): Promise<SessionMessage[]> {
  return await getSessionMessages(sessionId, {
    dir,
    ...(limit === undefined ? {} : { limit }),
    sessionStore: {
      load: async () => {
        const bytes = await transcript();
        return bytes === null ? null : entries(bytes);
      },
      append: async () => {
        await Promise.resolve();
      },
    },
  });
}

/** The conversation in `place`, at most `limit` messages of it, none if it can't be read. */
async function messages(
  place: Place,
  sessionId: string,
  limit?: number,
): Promise<SessionMessage[]> {
  try {
    return await place.conversation(sessionId, limit);
  } catch (error) {
    log.debug(`Claude's conversation ${sessionId} couldn't be read`, error);
    return [];
  }
}

/** The entries of a transcript, each line of `bytes` that holds one, as the SDK reads its own. */
function entries(bytes: Buffer): SessionStoreEntry[] {
  return bytes.toString("utf8").split("\n").flatMap((line) => {
    const read = Entry.safeParse(parsedJson(line));
    return read.success ? [read.data] : [];
  });
}
