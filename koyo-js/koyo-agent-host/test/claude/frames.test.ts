import type { SDKRateLimitInfo } from "@anthropic-ai/claude-agent-sdk";
import { describe, expect, test } from "bun:test";

import {
  apiRetry,
  assistant,
  blockStart,
  blockStop,
  boundary,
  informational,
  message,
  messageDelta,
  messageStart,
  rateLimit,
  replay,
  status,
  stream,
  success,
  textBlock,
  textDelta,
  thinkingBlock,
  thinkingDelta,
  toolResults,
  toolUse,
} from "../fixtures/claude/frames";
import { SKY, textTurn } from "../fixtures/claude/sessions";
import { mapped, ofType } from "./mapped";

describe("text and thinking", () => {
  test("a text block streams into one item, which its snapshot settles", () => {
    const { events, send } = mapped();
    send(...textTurn("p1").filter((frame) => frame.type !== "result"));
    expect(events).toEqual([
      {
        type: "item.started",
        key: "msg_011CggdQ7qq4WaL7TjL1qvXv:text:0",
        item: { kind: "assistant_text", payload: { text: "" } },
      },
      {
        type: "item.appended",
        key: "msg_011CggdQ7qq4WaL7TjL1qvXv:text:0",
        text: "Sunlight holds every color, ",
      },
      {
        type: "item.appended",
        key: "msg_011CggdQ7qq4WaL7TjL1qvXv:text:0",
        text: "but air scatters blue the most.",
      },
      {
        type: "item.updated",
        key: "msg_011CggdQ7qq4WaL7TjL1qvXv:text:0",
        item: { kind: "assistant_text", payload: { text: SKY } },
        status: "completed",
      },
    ]);
  });

  test("thinking is reasoning, and a thinking block whose text is withheld shows nothing", () => {
    const { events, send } = mapped();
    send(
      stream(messageStart("m1")),
      stream(blockStart(0, thinkingBlock())),
      stream(thinkingDelta(0, "")),
      assistant(message("m1", [thinkingBlock()])),
      stream(blockStop(0)),
      stream(blockStart(1, thinkingBlock())),
      stream(thinkingDelta(1, "Rayleigh scattering.")),
      assistant(message("m1", [thinkingBlock()])),
      stream(blockStop(1)),
    );
    expect(events).toEqual([
      {
        type: "item.started",
        key: "m1:thinking:1",
        item: { kind: "reasoning", payload: { text: "" } },
      },
      { type: "item.appended", key: "m1:thinking:1", text: "Rayleigh scattering." },
      {
        type: "item.updated",
        key: "m1:thinking:1",
        item: { kind: "reasoning", payload: { text: "Rayleigh scattering." } },
        status: "completed",
      },
    ]);
  });

  test("a block is found by its place among its kind, as each snapshot has one block", () => {
    const { events, send } = mapped();
    send(
      stream(messageStart("m1")),
      stream(blockStart(0, thinkingBlock())),
      stream(thinkingDelta(0, "Think.")),
      assistant(message("m1", [thinkingBlock("Think.")])),
      stream(blockStop(0)),
      stream(blockStart(1, textBlock(""))),
      stream(textDelta(1, "Say.")),
      assistant(message("m1", [textBlock("Say, whole.")])),
      stream(blockStop(1)),
    );
    expect(ofType(events, "item.updated").map((event) => [event.key, event.item])).toEqual([
      ["m1:thinking:0", { kind: "reasoning", payload: { text: "Think." } }],
      ["m1:text:0", { kind: "assistant_text", payload: { text: "Say, whole." } }],
    ]);
  });

  test("a snapshot of a block that never streamed shows it whole", () => {
    const { events, send } = mapped();
    send(assistant(message("m1", [textBlock("All at once.")])));
    expect(events).toEqual([
      {
        type: "item.updated",
        key: "m1:text:0",
        item: { kind: "assistant_text", payload: { text: "All at once." } },
        status: "completed",
      },
    ]);
  });

  test("what the turn left open is the actor's to close; its text isn't kept after", () => {
    const { frames, events, send } = mapped();
    const streamed = [
      stream(messageStart("m1")),
      stream(blockStart(0, textBlock(""))),
      stream(textDelta(0, "1\n2")),
    ];
    send(...streamed);
    const shown = events.length;
    frames.end("completed");
    expect(events).toHaveLength(shown);
    send(...streamed);
    expect(events.at(shown)).toMatchObject({ type: "item.started", key: "m1:text:0" });
  });

  test("a replay of what was said, as a compaction's summary, isn't shown again", () => {
    const { events, send } = mapped();
    send(replay("This session is being continued from a previous conversation."));
    expect(events).toEqual([]);
  });
});

describe("usage", () => {
  test("is counted from message_start and message_delta, with the context it leaves", () => {
    const { usages, send } = mapped();
    send(
      stream(messageStart("m1", { input: 2, output: 1, cacheRead: 100, cacheCreation: 28_562 })),
      stream(messageDelta(104)),
    );
    expect(usages.at(-1)).toEqual({
      type: "usage",
      usage: {
        inputTokens: 2,
        outputTokens: 104,
        cacheReadTokens: 100,
        cacheCreationTokens: 28_562,
        costUsd: null,
        contextTokens: 2 + 100 + 28_562 + 104,
        contextWindow: null,
      },
    });
  });
});

describe("compaction", () => {
  test("a /compact turn is one item, from its status, result and boundary frames", () => {
    const { frames, events, usages, send } = mapped(true);
    send(
      status("compacting"),
      status(null, { compact_result: "success" }),
      boundary(28_812, 9578),
      replay("This session is being continued from a previous conversation."),
    );
    expect(events).toEqual([
      {
        type: "item.started",
        key: "turn-1:compaction:1",
        item: { kind: "compaction", payload: { trigger: "manual", before: null, after: null } },
      },
      {
        type: "item.updated",
        key: "turn-1:compaction:1",
        item: { kind: "compaction", payload: { trigger: "manual", before: null, after: null } },
        status: "completed",
      },
      {
        type: "item.updated",
        key: "turn-1:compaction:1",
        item: { kind: "compaction", payload: { trigger: "manual", before: 28_812, after: 9578 } },
        status: "completed",
      },
    ]);
    expect(frames.compacted).toBe(true);
    expect(usages.at(-1)).toMatchObject({ usage: { contextTokens: 9578 } });
  });

  test("a /compact that didn't compact says why in its result, as a notice", () => {
    const { frames, events } = mapped(true);
    const said = "Not enough messages to compact.";
    expect(frames.result(success(["p1"], { text: said }), false).ending.outcome).toBe("completed");
    expect(events).toEqual([{ type: "notice", level: "info", text: said }]);
  });

  test("the result of any other turn says nothing of it", () => {
    const { frames, events } = mapped();
    frames.result(success(["p1"], { text: "Done." }), false);
    expect(events).toEqual([]);
  });

  test("a compaction that failed says why", () => {
    const { events, send } = mapped();
    send(
      status("compacting"),
      status(null, { compact_result: "failed", compact_error: "Not enough messages to compact." }),
    );
    expect(events.slice(1)).toEqual([
      {
        type: "item.updated",
        key: "turn-1:compaction:1",
        item: { kind: "compaction", payload: { trigger: "auto", before: null, after: null } },
        status: "failed",
      },
      { type: "notice", level: "error", text: "Not enough messages to compact." },
    ]);
  });
});

describe("notices", () => {
  test("the API retrying is said once a turn", () => {
    const { events, send } = mapped();
    send(apiRetry(1), apiRetry(2), apiRetry(3));
    expect(events).toEqual([{
      type: "notice",
      level: "warning",
      text: "Claude's API answered with an error; Claude Code is trying again.",
    }]);
  });

  test("no answer from the API at all is said as what it is", () => {
    const { events, send } = mapped();
    send(apiRetry(1, null));
    expect(events).toEqual([{
      type: "notice",
      level: "warning",
      text: "Claude's API can't be reached; Claude Code is trying again.",
    }]);
  });

  test("the CLI's warnings and notices are shown, its info and suggestions aren't", () => {
    const { events, send } = mapped();
    send(
      informational("info", "Loaded 3 skills."),
      informational("suggestion", "Try /review."),
      informational("warning", "Your settings file has an error."),
      informational("notice", "Auto mode is on."),
    );
    expect(events).toEqual([
      { type: "notice", level: "warning", text: "Your settings file has an error." },
      { type: "notice", level: "info", text: "Auto mode is on." },
    ]);
  });

  test("a message of no model is the CLI's own words, an error when it says one", () => {
    const { events, send } = mapped();
    send(assistant(message("m1", [textBlock("API Error: 500 Internal error")], "<synthetic>"), {
      error: "server_error",
    }));
    expect(events).toEqual([
      { type: "notice", level: "error", text: "API Error: 500 Internal error" },
    ]);
  });

  test("a usage limit gives the time it resets, said once", () => {
    const { frames, events, send } = mapped();
    send(
      rateLimit({ status: "allowed", resetsAt: 1_793_865_600, overageStatus: "rejected" }),
      rateLimit({ status: "rejected", resetsAt: 1_793_865_600, overageStatus: "rejected" }),
      rateLimit({ status: "rejected", resetsAt: 1_793_865_600, overageStatus: "rejected" }),
    );
    expect(events).toEqual([
      { type: "notice", level: "warning", text: "Claude's usage limit is reached." },
    ]);
    expect(frames.signs(false).limited).toEqual({ retryAt: "2026-11-05T08:00:00.000Z" });
  });

  test("a rate-limit frame says the account's limits, each window and scope it carried", () => {
    const { events, limits, send } = mapped();
    const info: SDKRateLimitInfo & { unifiedWindows: unknown; usageScopes: unknown } = {
      status: "allowed_warning",
      resetsAt: 1_793_865_600,
      rateLimitType: "seven_day",
      utilization: 0.82,
      unifiedWindows: {
        five_hour: { utilization: 0.31, resetsAt: 1_793_822_400, status: "allowed" },
        seven_day: { utilization: "lots", resetsAt: 1_793_865_600, status: "allowed_warning" },
      },
      usageScopes: {
        claimed: { usage_scope: "9f1c2a7b3e44", utilization: 1, resets_at: 1_798_704_000 },
        others: {
          "264d05e766ec": { utilization: 0.57, resets_at: 1_798_099_200 },
          "5b0e": { utilization: "lots", resets_at: 1_798_099_200 },
        },
      },
    };
    send(rateLimit(info));
    send(rateLimit({ status: "allowed" }));
    expect(events).toEqual([]);
    expect(limits).toEqual([
      {
        type: "limits",
        limits: {
          provider: "claude",
          account: null,
          status: "allowed_warning",
          window: "seven_day",
          utilization: 0.82,
          resetsAt: "2026-11-05T08:00:00.000Z",
          fiveHour: { utilization: 0.31, resetsAt: "2026-11-04T20:00:00.000Z", status: "allowed" },
          sevenDay: null,
          scopes: [
            { id: "264d05e766ec", utilization: 0.57, resetsAt: "2026-12-24T08:00:00.000Z" },
            { id: "9f1c2a7b3e44", utilization: 1, resetsAt: "2026-12-31T08:00:00.000Z" },
          ],
          claimed: "9f1c2a7b3e44",
          model: null,
        },
      },
      {
        type: "limits",
        limits: {
          provider: "claude",
          account: null,
          status: "allowed",
          window: null,
          utilization: null,
          resetsAt: null,
          fiveHour: null,
          sevenDay: null,
          scopes: [],
          claimed: null,
          model: null,
        },
      },
    ]);
  });

  test("a usage limit the overage covers isn't one", () => {
    const { frames, events, send } = mapped();
    send(rateLimit({ status: "rejected", resetsAt: 1_793_865_600, overageStatus: "allowed" }));
    expect(events).toEqual([]);
    expect(frames.signs(false).limited).toBeNull();
  });
});

describe("completed answer tracking", () => {
  test("a streamed end_turn reply survives a stray is_error on the success result", () => {
    const { frames, send } = mapped();
    send(...textTurn("p1").filter((frame) => frame.type !== "result"));
    expect(frames.result(success(["p1"], { isError: true, text: SKY }), false).ending)
      .toEqual({ outcome: "completed", failure: null });
  });

  test("two-frame thinking then text snapshot with stop_reason end_turn records the answer", () => {
    const { frames, send } = mapped();
    const answer = "I recommend building Dismiss all.";
    send(
      assistant({ ...message("m1", [thinkingBlock("Checking.")]), stop_reason: "end_turn" }),
      assistant({ ...message("m1", [textBlock(answer)]), stop_reason: "end_turn" }),
    );
    expect(frames.result(success(["p1"], { isError: true, text: answer }), false).ending)
      .toEqual({ outcome: "completed", failure: null });
  });

  test("an interim text followed by a tool call is not treated as a completed answer", () => {
    const { frames, send } = mapped();
    const interim = "Checking the code.";
    send(
      stream(messageStart("m1")),
      stream(blockStart(0, textBlock(""))),
      stream(textDelta(0, interim)),
      assistant(message("m1", [textBlock(interim)])),
      stream(blockStop(0)),
      stream(blockStart(1, toolUse("t1", "Bash", {}))),
      assistant(message("m1", [toolUse("t1", "Bash", { command: "ls" })])),
      stream(blockStop(1)),
      stream(messageDelta(40, "tool_use")),
      toolResults([{ id: "t1", content: "denied", isError: true }]),
    );
    expect(frames.result(success(["p1"], { isError: true, text: interim }), false).ending)
      .toEqual({
        outcome: "failed",
        failure: {
          kind: "api",
          message: "Claude stopped with an error.",
          retryAt: null,
          actionUrl: null,
        },
      });
  });

  test("a synthetic error message after an answer clears the completed answer", () => {
    const { frames, send } = mapped();
    send(
      ...textTurn("p1").filter((frame) => frame.type !== "result"),
      assistant(message("m_err", [textBlock("API Error: 500")], "<synthetic>"), {
        error: "server_error",
      }),
    );
    expect(frames.result(success(["p1"], { isError: true, text: "API Error: 500" }), false).ending)
      .toEqual({
        outcome: "failed",
        failure: {
          kind: "api",
          message: "API Error: 500",
          retryAt: null,
          actionUrl: null,
        },
      });
  });
});
