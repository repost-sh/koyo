import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { afterEach, describe, expect, test } from "bun:test";

import type { ChecklistEntry } from "../../src/progress/entries";
import { AcpRpc } from "../../src/providers/acp/rpc";
import { grokSessionDir } from "../../src/providers/grok/meta";
import { GrokObserver } from "../../src/providers/grok/subagents";
import { parseGrokUsage } from "../../src/providers/grok/transcript";
import type { DriverEvent, SessionSink } from "../../src/providers/provider";
import { MockAcpPeer } from "../acp/support";
import { removeScratch, scratch } from "../support/scratch";

afterEach(removeScratch);

function makeSink(): {
  readonly events: DriverEvent[];
  readonly plans: ChecklistEntry[][];
  readonly sink: SessionSink;
} {
  const events: DriverEvent[] = [];
  const plans: ChecklistEntry[][] = [];
  const sink: SessionSink = {
    event: (event) => {
      events.push(event);
    },
    ask: async () => await Promise.resolve({
      kind: "approval",
      decision: "allow",
      message: null,
    }),
    plan: {
      update: async () => await Promise.resolve({ refused: false, text: "" }),
      current: () => null,
      sync: (entries) => {
        plans.push([...entries]);
      },
    },
  };
  return { events, plans, sink };
}

describe("GrokObserver and subagent streams", () => {
  test("streams live child session/update events without leaking into parent usage", async () => {
    const home = scratch();
    const cwd = "/work/demo";
    const childId = "child-uuid-live";
    const { events, plans, sink } = makeSink();
    const observer = new GrokObserver(sink);
    const peer = new MockAcpPeer((packet, p) => {
      p.reply(packet.id, {});
    });
    const rpc = new AcpRpc(peer.transport);
    observer.onSession("parent-session", { HOME: home, GROK_HOME: home }, { cwd, rpc });

    expect(observer.onTool({
      toolCallId: "spawn-1",
      title: "spawn_subagent",
      rawInput: {
        description: "Altitude review",
        subagent_type: "reviewer",
        prompt: "Check depth",
      },
    }, "running")).toBe(true);
    expect(events[0]).toMatchObject({
      type: "subagent.started",
      key: "spawn-1",
      subagent: { description: "Altitude review", agentType: "reviewer" },
    });

    observer.onNotification("_x.ai/session_notification", {
      sessionId: "parent-session",
      update: {
        sessionUpdate: "subagent_spawned",
        subagent_id: childId,
        child_session_id: childId,
        description: "Altitude review",
        model: "grok-4.7",
      },
    });

    expect(observer.onTool({
      toolCallId: "spawn-1",
      content: [{
        type: "content",
        content: { type: "text", text: `Subagent started in background.\nsubagent_id: ${childId}` },
      }],
    }, "completed")).toBe(true);
    expect(events.some((e) => e.type === "subagent.ended")).toBe(false);

    observer.onChildUpdate(childId, {
      sessionUpdate: "tool_call",
      toolCallId: "child-tc-1",
      title: "run_terminal_command",
      rawInput: { command: "git diff", description: "Inspect diff" },
    });
    observer.onChildUpdate(childId, {
      sessionUpdate: "agent_message_chunk",
      content: { type: "text", text: "Found two issues." },
    });
    observer.onNotification("_x.ai/session_notification", {
      sessionId: childId,
      update: {
        sessionUpdate: "turn_completed",
        usage: { inputTokens: 4_000, outputTokens: 1_000, totalTokens: 5_000 },
      },
    });
    expect(observer.takeTurnUsage()).toBeNull();
    expect(events.some((e) => e.type === "subagent.event"
      && e.key === "spawn-1"
      && e.event.type === "item.started")).toBe(true);

    observer.onNotification("_x.ai/session_notification", {
      sessionId: "parent-session",
      update: {
        sessionUpdate: "subagent_finished",
        subagent_id: childId,
        child_session_id: childId,
        status: "completed",
        tool_calls: 1,
        tokens_used: 5_000,
      },
    });
    expect(events.some((e) => e.type === "subagent.ended"
      && e.key === "spawn-1"
      && e.outcome === "completed"
      && e.summary === "Found two issues."
      && e.usage?.tokens === 5_000)).toBe(true);

    observer.onNotification("_x.ai/session_notification", {
      sessionId: "parent-session",
      update: {
        sessionUpdate: "model_changed",
        model_id: "grok-4.7",
        context_window_selection: 500_000,
      },
    });

    observer.onNotification("_x.ai/session_notification", {
      sessionId: "parent-session",
      update: {
        sessionUpdate: "turn_completed",
        usage: {
          inputTokens: 90_000,
          outputTokens: 2_500,
          cachedReadTokens: 50_000,
          cacheCreationTokens: 0,
          costUsdTicks: 1_069_600_000,
        },
      },
    });
    expect(observer.takeTurnUsage()).toMatchObject({
      inputTokens: 90_000,
      outputTokens: 2_500,
      cacheReadTokens: 50_000,
      costUsd: 0.10696,
      contextWindow: 500_000,
    });

    observer.onTool({
      toolCallId: "todo-1",
      title: "todo_write",
      rawInput: { todos: [{ content: "Audit Grok", status: "in_progress" }] },
    }, "completed");
    expect(plans).toEqual([[{ content: "Audit Grok", status: "running" }]]);
    observer.dispose();
    await rpc.close();
  });

  test("falls back to updates.jsonl when child did not stream live over RPC", async () => {
    const home = scratch();
    const cwd = "/work/demo";
    const childId = "child-uuid-journal";
    const childDir = grokSessionDir(home, cwd, childId);
    mkdirSync(childDir, { recursive: true });
    writeFileSync(join(childDir, "updates.jsonl"), `${[
      JSON.stringify({
        method: "session/update",
        params: {
          sessionId: childId,
          update: {
            sessionUpdate: "agent_message_chunk",
            content: { type: "text", text: "Journal fallback summary." },
          },
        },
      }),
    ].join("\n")}\n`);

    const { events, sink } = makeSink();
    const observer = new GrokObserver(sink);
    const peer = new MockAcpPeer((packet, p) => {
      p.reply(packet.id, {});
    });
    const rpc = new AcpRpc(peer.transport);
    observer.onSession("parent-session", { HOME: home, GROK_HOME: home }, { cwd, rpc });
    observer.onNotification("_x.ai/session/update", {
      sessionId: "parent-session",
      update: {
        sessionUpdate: "subagent_spawned",
        subagent_id: childId,
        child_session_id: childId,
        description: "Offline review",
      },
    });
    observer.onNotification("_x.ai/session/update", {
      sessionId: "parent-session",
      update: {
        sessionUpdate: "subagent_finished",
        subagent_id: childId,
        child_session_id: childId,
        status: "completed",
      },
    });
    await Bun.sleep(40);
    expect(events.some((e) => e.type === "subagent.ended"
      && e.summary === "Journal fallback summary.")).toBe(true);
    observer.dispose();
    await rpc.close();
  });

  test("parses Grok costUsdTicks accurately", () => {
    expect(parseGrokUsage({
      inputTokens: 1000,
      outputTokens: 200,
      costUsdTicks: 126_890_500,
    })).toMatchObject({
      inputTokens: 1000,
      outputTokens: 200,
      costUsd: 0.01268905,
    });
    expect(parseGrokUsage({})).toBeNull();
  });
});
