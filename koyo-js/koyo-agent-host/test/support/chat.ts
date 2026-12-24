import type { Places } from "../../src/place/place";
import type { RunId } from "../../src/protocol/ids";
import type { Thread } from "../../src/protocol/model";
import { FakeProvider } from "../../src/providers/fake";
import type { Capabilities } from "../../src/providers/provider";
import { Store } from "../../src/store/store";
import { Pictures } from "../../src/threads/renditions";
import { Threads } from "../../src/threads/threads";
import { prompt } from "./actor";
import { PLACES } from "./places";
import { CREATE } from "./records";
import { scratch } from "./scratch";
import { settle } from "./wait";

export interface Chat {
  readonly store: Store;
  readonly provider: FakeProvider;
  readonly threads: Threads;
  readonly thread: Thread;
}

const opened: Store[] = [];

/**
 * A chat in `cwd`, of the place `places` say, whose store `closeChats`, which a test file runs
 * after each test, closes.
 */
export function chat(
  cwd = "/work",
  capabilities: Partial<Capabilities> = {},
  places: Places = PLACES,
): Chat {
  const store = Store.open(":memory:");
  opened.push(store);
  const provider = new FakeProvider({ capabilities });
  const threads = new Threads({
    store,
    providers: [provider],
    attachments: scratch(),
    pictures: Pictures.open(scratch(), scratch()),
    koyo: "/Applications/Koyo.app/Contents/MacOS/koyo",
    machine: "/not/here/machine.json",
    readings: "/not/here/readings.json",
    places,
    now: () => new Date().toISOString(),
  });
  return { store, provider, threads, thread: threads.create({ ...CREATE, cwd }) };
}

/** Closes the store of every chat `chat` made. */
export function closeChats(): void {
  for (const store of opened.splice(0)) {
    store.close();
  }
}

/** A turn of `text`, started, which the session says it started. */
export async function running(on: Chat, text = "Find the flaky test."): Promise<RunId> {
  const { runId } = on.threads.actor(on.thread.id).send(prompt(text), "auto");
  on.provider.session.started();
  await settle();
  return runId;
}

/** A turn of `text`, from start to finish. */
export async function said(on: Chat, text: string): Promise<RunId> {
  const runId = await running(on, text);
  on.provider.session.finished();
  await settle();
  return runId;
}

/** What the chat shows the person said. */
export function shown(on: Chat): string[] {
  return on.store.latest(on.thread.id, 10).runs.map((run) => run.prompt.text);
}

/** The chat as the store keeps it. */
export function stored(on: Chat): Thread {
  const thread = on.store.thread(on.thread.id);
  if (thread === undefined) {
    throw new Error("The thread isn't stored.");
  }
  return thread;
}
