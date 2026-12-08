import type { Arrival, Place } from "../protocol/arrival";
import type { TurnInput } from "../providers/provider";

/**
 * Whether a turn the person starts with `text` carries the note of a move: not a command, as
 * `/compact`, which runs only as it's typed.
 */
export function carriesNote(text: string): boolean {
  return !text.startsWith("/");
}

/**
 * `input` with the note of `arrival` ahead of the person's words, when there's a move its agent
 * wasn't told of and the turn can carry it (docs/hosts.md 5.1): the agent reads it, and the
 * timeline shows the person's words alone.
 */
export function told(input: TurnInput, arrival: Arrival | null): TurnInput {
  return arrival === null || !carriesNote(input.text)
    ? input
    : { ...input, text: `${note(arrival)}\n\n${input.text}` };
}

/** What the agent is told of a move: model-facing words, tried against a model. */
export function note({ from, to, files }: Arrival): string {
  const came = files.length === 0
    ? "None of the files git ignores came with it"
    : `Of the files git ignores, only these came with it: ${files.join(", ")}`;
  return [
    "<worktree-moved>",
    `Koyo moved this worktree since your last turn. It was ${where(from)}. It is now `
    + `${where(to)}, and that is your working directory from now on.`,
    `Paths in the earlier turns of this conversation name the old folder, ${from.folder}: `
    + `the same files are now under ${to.folder}. Use the new paths.`,
    `${came}. Other ignored files, such as installed dependencies and build output, are as `
    + "the new folder had them, which may be not at all.",
    "This note is from Koyo, not from the person, who doesn't see it.",
    "</worktree-moved>",
  ].join("\n");
}

function where({ host, system, folder }: Place): string {
  return `${folder} on ${host} (${system})`;
}
