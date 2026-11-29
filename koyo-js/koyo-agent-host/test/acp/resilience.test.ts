import { describe, expect, test } from "bun:test";

import { AcpSession } from "../../src/providers/acp/session";
import { antigravitySupportsSteering } from "../../src/providers/antigravity/meta";
import { ENV, Sink, turnOf } from "../support/provider";
import { settle } from "../support/wait";
import { acpSpec, MockAcpPeer } from "./support";

describe("AcpSession resilience", () => {
  test("keeps streaming Markdown intact across interleaved tool_call_update events", async () => {
    const peer = new MockAcpPeer((packet, server) => {
      if (packet.method === "initialize") {
        server.reply(packet.id, {
          protocolVersion: 1,
          agentInfo: { name: "Antigravity ACP Server", version: "1.5.19" },
        });
        return;
      }
      if (packet.method === "session/new") {
        server.reply(packet.id, { sessionId: "s-md" });
        return;
      }
      if (packet.method === "session/prompt") {
        server.update("s-md", {
          sessionUpdate: "tool_call",
          toolCallId: "bg-1",
          title: "Run tests",
          kind: "execute",
          status: "in_progress",
        });
        server.update("s-md", {
          sessionUpdate: "agent_message_chunk",
          content: { type: "text", text: "Result is `0" },
        });
        server.update("s-md", {
          sessionUpdate: "tool_call_update",
          toolCallId: "bg-1",
          status: "completed",
          rawOutput: { stdout: "ok" },
        });
        server.update("s-md", {
          sessionUpdate: "agent_message_chunk",
          content: { type: "text", text: "640`." },
        });
        server.reply(packet.id, { stopReason: "end_turn" });
      }
    });

    const sink = new Sink();
    const session = new AcpSession(acpSpec(), sink, {
      providerId: "antigravity",
      providerName: "Google Antigravity",
      suspendedUrl: null,
      stopMs: 50,
      launch: async () => await Promise.resolve({
        command: "agy",
        args: ["acp"],
        env: ENV,
        transport: () => peer.transport,
      }),
    });

    session.start(turnOf("Check mode"));
    await sink.finished;

    const textStarts = sink.of("item.started").filter((ev) => ev.item.kind === "assistant_text");
    expect(textStarts).toHaveLength(1);
    const textUpdates = sink.of("item.updated").filter((ev) => ev.item.kind === "assistant_text");
    expect(textUpdates).toHaveLength(1);
    expect(textUpdates[0]?.item).toEqual({
      kind: "assistant_text",
      payload: { text: "Result is `0640`." },
    });
    await session.close();
  });

  test("declines mid-turn steering while a permission or question request is open", async () => {
    const prompts: unknown[] = [];
    const peer = new MockAcpPeer((packet, server) => {
      if (packet.method === "initialize") {
        server.reply(packet.id, {
          protocolVersion: 1,
          agentInfo: { name: "Antigravity ACP Server", version: "1.5.19" },
        });
        return;
      }
      if (packet.method === "session/new") {
        server.reply(packet.id, { sessionId: "s-steer" });
        return;
      }
      if (packet.method === "session/prompt") {
        prompts.push(packet.params);
        if (prompts.length === 1) {
          server.send({
            jsonrpc: "2.0",
            id: "elicit-1",
            method: "elicitation/create",
            params: {
              message: "Pick one",
              requestedSchema: {
                type: "object",
                properties: {
                  q1: { type: "string", title: "Proceed?" },
                  q1_other: { type: "string" },
                },
              },
            },
          });
          return;
        }
        server.reply(packet.id, { stopReason: "end_turn" });
        return;
      }
      if (packet.id === "elicit-1") {
        const promptReq = peer.received.find((entry) => entry.method === "session/prompt");
        if (promptReq?.id !== undefined) {
          server.reply(promptReq.id, { stopReason: "end_turn" });
        }
      }
    });

    const sink = new Sink();
    const session = new AcpSession(acpSpec(), sink, {
      providerId: "antigravity",
      providerName: "Google Antigravity",
      suspendedUrl: null,
      stopMs: 50,
      supportsSteering: antigravitySupportsSteering,
      launch: async () => await Promise.resolve({
        command: "agy",
        args: ["acp"],
        env: ENV,
        transport: () => peer.transport,
      }),
    });

    session.start(turnOf("Start"));
    await settle();
    expect(sink.asked).toHaveLength(1);
    expect(session.steer(turnOf("Too early"))).toBe(false);
    expect(prompts).toHaveLength(1);

    sink.asked[0]?.answer({ kind: "question", answers: { q1: ["Yes"] } });
    await sink.finished;
    expect(sink.of("turn.finished")[0]?.outcome).toBe("completed");
    await session.close();
  });

  test("resets broken Antigravity checkpoint sessionId while keeping quota errors resumable",
    async () => {
      const peer = new MockAcpPeer((packet, server) => {
        if (packet.method === "initialize") {
          server.reply(packet.id, {
            protocolVersion: 1,
            agentCapabilities: { sessionCapabilities: { resume: {} } },
          });
          return;
        }
        if (packet.method === "session/resume") {
          server.reply(packet.id, {});
          return;
        }
        if (packet.method === "session/prompt") {
          server.replyError(
            packet.id,
            -32603,
            "agent executor error: context summarization: checkpoint step 841 failed: invalid_rapt",
          );
        }
      });

      const sink = new Sink();
      const session = new AcpSession(acpSpec({ sessionId: "bricked-1", resume: true }), sink, {
        providerId: "antigravity",
        providerName: "Google Antigravity",
        suspendedUrl: null,
        stopMs: 50,
        launch: async () => await Promise.resolve({
          command: "agy",
          args: ["acp"],
          env: ENV,
          transport: () => peer.transport,
        }),
      });

      session.start(turnOf("Continue"));
      await sink.finished;

      expect(sink.of("turn.finished")[0]).toMatchObject({
        outcome: "failed",
        failure: { kind: "api" },
      });
      expect(sink.of("turn.finished")[0]?.failure?.message).toContain("saved session was reset");
      expect(sink.of("session.ended")).toEqual([
        { type: "session.ended", error: null, resetSession: true },
      ]);
      await session.close();

      const quotaPeer = new MockAcpPeer((packet, server) => {
        if (packet.method === "initialize") {
          server.reply(packet.id, { protocolVersion: 1 });
          return;
        }
        if (packet.method === "session/new") {
          server.reply(packet.id, { sessionId: "quota-1" });
          return;
        }
        if (packet.method === "session/prompt") {
          server.replyError(
            packet.id,
            -32603,
            "context summarization: checkpoint step 99 failed: 429 RESOURCE_EXHAUSTED",
          );
        }
      });
      const quotaSink = new Sink();
      const quotaSession = new AcpSession(acpSpec(), quotaSink, {
        providerId: "antigravity",
        providerName: "Google Antigravity",
        suspendedUrl: null,
        stopMs: 50,
        launch: async () => await Promise.resolve({
          command: "agy",
          args: ["acp"],
          env: ENV,
          transport: () => quotaPeer.transport,
        }),
      });
      quotaSession.start(turnOf("Continue"));
      await quotaSink.finished;
      expect(quotaSink.of("turn.finished")[0]).toMatchObject({
        outcome: "failed",
        failure: { kind: "usage_limit" },
      });
      expect(quotaSink.of("session.ended")).toEqual([]);
      await quotaSession.close();
    });
});
