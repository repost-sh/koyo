import { existsSync, readdirSync } from "node:fs";
import { join } from "node:path";

import { z } from "zod";

import { claudeHome } from "../../place/here";
import type { Place } from "../../place/place";
import { projectName } from "../../place/transcripts";
import type { Conversations } from "../provider";
import { linesOf, parsedJson } from "../shared/files";

/** What an entry of a transcript says of the folder it was written in. */
const Placed = z.object({ cwd: z.string().min(1) });

/**
 * Where Claude keeps a conversation, under its configuration folder in the chat's place
 * (`Place.claude`): `<session>.jsonl`, its transcript, and the folder `<session>/` beside it,
 * which holds its subagents' transcripts and the tool results too long for the transcript, in
 * the folder Claude keeps the conversations of the session's working folder in (`deleteSession`
 * of the Agent SDK removes these two). Its file checkpoints stay where they are, as rewinding
 * files to before a move isn't offered (docs/hosts.md 5.1).
 */
export function claudeConversations(): Conversations {
  const folderOf = async (place: Place): Promise<string> => {
    return join(place.claude, "projects", projectName(await place.realPath()));
  };
  return {
    folder: folderOf,
    files: async (place, id) => {
      const transcript = `${id}.jsonl`;
      const found = await place.list(await folderOf(place), [transcript, id]);
      const beside = found.filter((path) => path !== transcript).toSorted(byName);
      return found.includes(transcript) ? [transcript, ...beside] : beside;
    },
    owns: (id, path) => {
      const [first, ...rest] = path.split("/");
      return isPlainName(id) && (rest.length === 0
        ? first === `${id}.jsonl`
        : first === id && rest.every(isPlainName));
    },
    remove: async (place, id) => {
      const folder = await folderOf(place);
      await place.remove([join(folder, `${id}.jsonl`), join(folder, id)]);
    },
  };
}

/**
 * What finds the folder Claude Code started a conversation in, among the folders Claude keeps
 * transcripts in as they are now, listed once for every conversation it's asked of: as the
 * conversation's transcript says, the working folder of its first entry that names one, which is
 * the folder Claude keeps the transcript for, as later ones name where the shell went since;
 * `null` when Claude keeps no transcript of it.
 */
export function claudeStartedIn(): (session: string) => string | null {
  const projects = join(claudeHome(), "projects");
  const folders = existsSync(projects) ? readdirSync(projects) : [];
  return (session) => {
    const transcript = `${session}.jsonl`;
    const folder = folders.find((name) => existsSync(join(projects, name, transcript)));
    return folder === undefined ? null : firstCwd(join(projects, folder, transcript));
  };
}

/** The working folder of the first entry of the transcript at `path` that names one. */
function firstCwd(path: string): string | null {
  for (const line of linesOf(path)) {
    const placed = Placed.safeParse(parsedJson(line));
    if (placed.success) {
      return placed.data.cwd;
    }
  }
  return null;
}

function byName(a: string, b: string): number {
  if (a === b) {
    return 0;
  }
  return a < b ? -1 : 1;
}

function isPlainName(name: string): boolean {
  return name !== "" && name !== "." && name !== ".." && !name.includes("/");
}
