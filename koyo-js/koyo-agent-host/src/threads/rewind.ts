import { basename, relative, resolve } from "node:path";

import type { Place } from "../place/place";
import { HostError } from "../protocol/errors";
import type { RunId } from "../protocol/ids";
import type { FilesBack } from "../protocol/methods";
import type { Prompt, Thread } from "../protocol/model";
import type { ChatView } from "../providers/provider";
import type { ThreadActor } from "./actor";
import { moved } from "./records";

/** The checkout a chat goes back in. */
export interface Checkout {
  /** Where its files are. */
  readonly place: Place;
  /** Whether another chat is at work in it. */
  readonly othersAtWork: () => boolean;
}

/** How a chat goes back. */
interface Going extends Checkout {
  /** Whether the files go back too. */
  readonly restoreFiles: boolean;
  readonly now: () => string;
}

/**
 * Goes back to before run `runId`, unless something's at work on the chat, and nothing may start
 * while it does. The files go first, as the provider forgets what it has of them once the
 * conversation goes on from there, and if they fail the chat stays as it was.
 */
export async function rewind(
  actor: ThreadActor,
  provider: ChatView,
  runId: RunId,
  going: Going,
): Promise<Prompt> {
  const { restoreFiles, now } = going;
  if (!provider.capabilities.rewind) {
    throw new HostError("conflict", "This chat's agent can't go back to an earlier message.");
  }
  if (restoreFiles && !provider.capabilities.restoreFiles) {
    throw new HostError("conflict", "This chat's agent can't restore files.");
  }
  const { state, thread } = actor;
  refuseWhileBusy(actor);
  state.goingBack = true;
  try {
    const before = thread.sessionId === null
      ? null
      : await provider.entryBefore(thread.sessionId, thread.cwd, runId);
    const runs = state.fromRun(runId);
    actor.closeSession();
    if (restoreFiles) {
      await putFilesBack(actor, provider, runId, going);
    }
    const at = now();
    state.commit({
      thread: {
        ...wentBack(state.thread, before, at),
        filesSettledAt: restoreFiles ? at : state.thread.filesSettledAt,
      },
      runs: runs.map((run) => moved(run, "removed")),
    });
    return runs[0].prompt;
  } finally {
    state.goingBack = false;
  }
}

/** What going back to before run `runId` could do to the files, changing none of them. */
export async function filesBack(
  actor: ThreadActor,
  provider: ChatView,
  runId: RunId,
  checkout: Checkout,
): Promise<FilesBack | null> {
  if (!provider.capabilities.rewind || !provider.capabilities.restoreFiles) {
    return null;
  }
  const { sessionId, cwd } = actor.thread;
  refuseWhileBusy(actor);
  actor.state.fromRun(runId);
  if (sessionId === null) {
    return null;
  }
  const changes = await provider.filesAt(sessionId, cwd, runId);
  if (changes === null || changes.files.length === 0) {
    return null;
  }
  const files = changes.files.map((file) => relative(cwd, resolve(cwd, file)));
  const blockedBy = checkout.othersAtWork()
    ? "Another chat is at work in this checkout."
    : await changedSince(checkout.place, files, actor.thread.filesSettledAt);
  return { ...changes, files, blocked: blockedBy };
}

/** Puts the files back as they were before run `runId`, if that's still safe. */
async function putFilesBack(
  actor: ThreadActor,
  provider: ChatView,
  runId: RunId,
  checkout: Checkout,
): Promise<void> {
  const back = await filesBack(actor, provider, runId, checkout);
  const { sessionId, cwd } = actor.thread;
  if (back === null || sessionId === null) {
    throw new HostError("conflict", "There are no files to put back.");
  }
  if (back.blocked !== null) {
    throw new HostError("conflict", back.blocked);
  }
  await provider.restoreFiles(sessionId, cwd, runId);
}

/**
 * What's written later than `since`, of `files` in the checkout's `place`, as a person reads it,
 * by name as the line may be cut short. Not knowing when takes everything for someone else's. A
 * file that isn't there has nothing to lose, whoever took it away.
 */
async function changedSince(
  place: Place,
  files: readonly string[],
  since: string | null,
): Promise<string | null> {
  const settled = since === null ? 0 : Date.parse(since);
  const written = await place.written(files);
  const [first, ...more] = written.filter(([, at]) => Math.trunc(at) > settled).map(([file]) => {
    return file;
  });
  if (first === undefined) {
    return null;
  }
  return more.length === 0
    ? `${basename(first)} changed since this chat last worked on it.`
    : `${basename(first)} and ${String(more.length)} more changed since this chat last worked on `
      + "them.";
}

function refuseWhileBusy(actor: ThreadActor): void {
  if (actor.thread.parent !== null) {
    throw new HostError("conflict", "A subagent's chat can't go back.");
  }
  if (actor.busy() || actor.state.next() !== undefined) {
    throw new HostError("conflict", "The chat is at work, or has messages waiting to go.");
  }
}

/** With nothing before it, the next turn starts a conversation of its own. */
function wentBack(thread: Thread, before: string | null, updatedAt: string): Thread {
  const sessionId = before === null ? null : thread.sessionId;
  return { ...thread, sessionId, resumeAt: before, updatedAt };
}
