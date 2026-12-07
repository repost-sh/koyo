import { afterEach, describe, expect, test } from "bun:test";
import { z } from "zod";

import { ThreadSummary } from "../src/protocol/model";
import type { FakeSession } from "../src/providers/fake";
import type { Subscriber } from "../src/threads/state";
import { prompt } from "./support/actor";
import { chat, closeChats, running, stored } from "./support/chat";
import { APPROVAL, CREATE } from "./support/records";
import { removeScratch } from "./support/scratch";
import { started } from "./support/subagents";
import { settle, until } from "./support/wait";

afterEach(() => {
  closeChats();
  removeScratch();
});

/** Waits until `session` was closed, which the stop ends with. */
async function closed(session: FakeSession): Promise<void> {
  expect(await until(() => session.closed, 1_000)).toBe(true);
  await settle();
}

describe("a chat whose tab closes", () => {
  test("stops as its person stopped it, its queue held and its asks cancelled", async () => {
    const on = chat();
    const { thread } = on;
    await running(on);
    const actor = on.threads.actor(thread.id);
    actor.send(prompt("Then fix it."), "queue");
    const session = on.provider.session;
    const refused = session.ask(APPROVAL).answer.catch((error: unknown) => error);
    await settle();

    on.threads.actor(thread.id).tab(false);
    expect(session.interrupts).toBe(1);
    expect(on.store.latest(thread.id, 10).runs.at(0)).toMatchObject({
      status: "stopping",
      stop: { by: "person" },
    });
    session.finished("interrupted");
    await closed(session);

    expect(await refused).toMatchObject({ message: "The turn ended." });
    const { runs, items, requests } = on.store.latest(thread.id, 10);
    expect(runs.map((run) => [run.status, run.stop?.by ?? null])).toStrictEqual([
      ["interrupted", "person"],
      ["queued", null],
    ]);
    expect(requests.map((request) => request.status)).toStrictEqual(["cancelled"]);
    expect(items.at(0)).toMatchObject({ kind: "user_message" });
    expect(stored(on)).toMatchObject({ tabOpen: false, queueHeld: true });
    expect(actor.hasSession()).toBe(false);
    expect(on.threads.busy()).toBe(false);
  });

  test("closes the session an idle chat keeps, and what runs beside it", async () => {
    const on = chat();
    const { thread } = on;
    await running(on);
    const session = on.provider.session;
    session.finished();
    session.report({ type: "background", tasks: 1 });
    await settle();
    expect(on.threads.busy()).toBe(true);

    on.threads.actor(thread.id).tab(false);
    await closed(session);

    expect(session.interrupts).toBe(0);
    expect(on.store.latest(thread.id, 10).runs.map((run) => run.status)).toStrictEqual([
      "completed",
    ]);
    expect(on.threads.actor(thread.id).hasSession()).toBe(false);
    expect(on.threads.busy()).toBe(false);
    expect(stored(on)).toMatchObject({ tabOpen: false, queueHeld: false });
  });

  test("closing again stops nothing more", async () => {
    const on = chat();
    const { thread } = on;
    await running(on);
    const session = on.provider.session;
    on.threads.actor(thread.id).tab(false);
    session.finished("interrupted");
    await closed(session);
    const before = stored(on);

    on.threads.actor(thread.id).tab(false);
    await settle(3);

    expect(session.interrupts).toBe(1);
    expect(on.provider.sessions).toHaveLength(1);
    expect(stored(on).seq).toBe(before.seq);
  });

  test("goes on when it's a subagent's: that's its parent's work", async () => {
    const on = chat();
    const parent = on.thread;
    await running(on, "Go.");
    const session = on.provider.session;
    session.report(started());
    await settle();
    const child = on.store.children(parent.id).at(0);
    if (child === undefined) {
      throw new Error("No subagent's thread was made.");
    }

    on.threads.actor(child).tab(false);
    await settle(3);

    expect(session.interrupts).toBe(0);
    expect(session.closed).toBe(false);
    expect(on.store.latest(child, 10).runs.map((run) => run.status)).toStrictEqual(["running"]);
    expect(on.store.latest(parent.id, 10).runs.map((run) => run.status))
      .toStrictEqual(["running"]);
  });
});

describe("a chat whose tab opens again", () => {
  test("has it noted and stops nothing", async () => {
    const on = chat();
    const { thread } = on;
    await running(on);
    on.provider.session.finished();
    await settle();
    on.threads.actor(thread.id).tab(false);
    await closed(on.provider.session);
    await running(on, "Once more.");
    const session = on.provider.session;

    on.threads.actor(thread.id).tab(true);
    await settle(3);

    expect(stored(on).tabOpen).toBe(true);
    expect(session.interrupts).toBe(0);
    expect(session.closed).toBe(false);
    expect(on.store.latest(thread.id, 10).runs.at(-1)?.status).toBe("running");
  });
});

const SummaryLine = z.object({ event: z.literal("thread.summary"), params: ThreadSummary });

/** A client that watches the threads: what it heard of each thread's tab, in order. */
function watcher(): Subscriber & { readonly tabs: [string, boolean][] } {
  const tabs: [string, boolean][] = [];
  return {
    tabs,
    send: (line) => {
      const said = SummaryLine.safeParse(JSON.parse(line));
      if (said.success) {
        tabs.push([said.data.params.id, said.data.params.tabOpen]);
      }
    },
  };
}

describe("every client that watches (docs/remote.md 6.3)", () => {
  test("hears a tab close and open again, whichever client said so", async () => {
    const on = chat();
    const [here, there] = [watcher(), watcher()];
    on.threads.watch(here);
    on.threads.watch(there);

    on.threads.actor(on.thread.id).tab(false);
    await settle(3);
    on.threads.actor(on.thread.id).tab(true);
    await settle(3);

    const heard: [string, boolean][] = [[on.thread.id, false], [on.thread.id, true]];
    expect(here.tabs).toStrictEqual(heard);
    expect(there.tabs).toStrictEqual(heard);
  });

  test("hears of a chat another client made, with its tab open", () => {
    const on = chat();
    const [here, there] = [watcher(), watcher()];
    on.threads.watch(here);
    on.threads.watch(there);

    const made = on.threads.create({ ...CREATE, cwd: "/elsewhere" });

    expect(here.tabs).toStrictEqual([[made.id, true]]);
    expect(there.tabs).toStrictEqual([[made.id, true]]);
  });
});
