import { describe, expect, test } from "bun:test";

import { carry, loadOf, type LoadSession } from "../src/providers/fake-load";

/** A session that keeps what it's told. */
function recorder(): { session: LoadSession; events: unknown[]; finished: Promise<void> } {
  const events: unknown[] = [];
  let ended = (): void => {};
  const finished = new Promise<void>((resolve) => {
    ended = resolve;
  });
  const session: LoadSession = {
    report: (event) => {
      events.push(event);
    },
    startsText: (key) => {
      events.push({ type: "started", key });
    },
    finished: () => {
      ended();
    },
  };
  return { session, events, finished };
}

describe("the fake's load for the perf scenes", () => {
  test("is asked for by a turn's opening words, within bounds, and by nothing else", () => {
    expect(loadOf("Stream 200 tokens a second for 30 seconds")).toEqual({
      kind: "stream",
      rate: 200,
      seconds: 30,
    });
    expect(loadOf("Make 2000 items")).toEqual({ kind: "fill", count: 2000 });
    expect(loadOf("Stream 0 tokens a second for 3 seconds")).toBeUndefined();
    expect(loadOf("Make 100001 items")).toBeUndefined();
    expect(loadOf("hello")).toBeUndefined();
  });

  test("streams one appended token each at the rate asked, then completes the answer and the turn",
    async () => {
      const { session, events, finished } = recorder();
      const began = performance.now();
      carry(session, { kind: "stream", rate: 100, seconds: 1 }, 1);
      await finished;
      const took = performance.now() - began;
      const appended = events.filter((event) =>
        typeof event === "object" && event !== null && "type" in event
        && event.type === "item.appended");
      expect(appended).toHaveLength(100);
      expect(took).toBeGreaterThanOrEqual(950);
      expect(events.at(-1)).toMatchObject({ type: "item.updated", status: "completed" });
    });

  test("fills a thread with the items asked for, each completed, and ends the turn", async () => {
    const { session, events, finished } = recorder();
    carry(session, { kind: "fill", count: 3 }, 2);
    await finished;
    expect(events).toHaveLength(6);
    expect(events[1]).toMatchObject({ type: "item.updated", key: "fill-2-0", status: "completed" });
  });
});
