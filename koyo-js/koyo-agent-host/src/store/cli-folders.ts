import type { Database } from "bun:sqlite";
import { z } from "zod";

import { log } from "../log";
import type { ProviderId } from "../protocol/model";
import { antigravityStartedIn } from "../providers/antigravity/conversations";
import { claudeStartedIn } from "../providers/claude/conversations";
import { opencodeStartedIn } from "../providers/opencode/sessions";

/**
 * Where each agent whose CLI runs Koyo's chats keeps the folder a conversation of it started
 * in. Gemini's CLI runs none.
 */
const STARTED_IN: Readonly<Record<ProviderId, (conversation: string) => string | null>> = {
  claude: claudeStartedIn,
  opencode: opencodeStartedIn,
  antigravity: antigravityStartedIn,
};

/** A CLI chat kept with its conversation and without the folder its CLI started in. */
const Unplaced = z.object({ id: z.string(), provider: z.string(), conversation: z.string() });

/**
 * Gives each CLI chat a build before this one kept the folder its CLI started in, as its agent's
 * own files keep its conversation's. One in no conversation, or in one they keep no folder of,
 * stays in none: when its worktree moves, it stays where it is.
 */
export function placeCliChats(db: Database): void {
  const sql = "SELECT id, provider, conversation FROM cli_chats WHERE conversation IS NOT NULL";
  for (const row of db.query(sql).all()) {
    const chat = Unplaced.parse(row);
    const cwd = startedIn(chat.provider, chat.conversation);
    if (cwd !== null) {
      db.query("UPDATE cli_chats SET cwd = ? WHERE id = ?").run(cwd, chat.id);
    }
  }
}

/**
 * The folder `provider`'s CLI started `conversation` in, as its files say; `null` when they say
 * none, or can't be read, which leaves the store as it opens.
 */
function startedIn(provider: ProviderId, conversation: string): string | null {
  const find = STARTED_IN[provider];
  if (find === undefined) {
    return null;
  }
  try {
    return find(conversation);
  } catch (error) {
    log.warn(`Where ${provider}'s conversation ${conversation} started couldn't be read`, error);
    return null;
  }
}
