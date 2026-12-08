import { existsSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { z } from "zod";

import { followed, foreignRow } from "../shared/files";

/** What `agy` keeps of a conversation in its summaries, of what Koyo reads. */
const Summary = z.object({ workspace_uris: z.string() });
const Uris = z.array(z.string());

/**
 * The folder `agy` started conversation `conversation` in, as the summaries of its
 * conversations in its home folder say (measured on 1.5.25): the one folder of its workspace,
 * which `agy` names as it was given and, when links lead elsewhere, by its real path too. A
 * workspace that had other folders added to it names no one folder, and a conversation `agy`
 * keeps no summary of none at all: `null`, both.
 */
export function antigravityStartedIn(conversation: string): string | null {
  const home = process.env["HOME"] ?? homedir();
  const path = join(home, ".gemini", "antigravity-cli", "conversation_summaries.db");
  if (!existsSync(path)) {
    return null;
  }
  const query = "SELECT workspace_uris FROM conversation_summaries WHERE conversation_id = ?";
  const row = foreignRow(path, query, conversation);
  if (row === null) {
    return null;
  }
  const uris = Uris.parse(JSON.parse(Summary.parse(row).workspace_uris));
  const folders = uris.map((uri) => fileURLToPath(uri));
  const [first] = folders;
  return first !== undefined && new Set(folders.map(followed)).size === 1 ? first : null;
}
