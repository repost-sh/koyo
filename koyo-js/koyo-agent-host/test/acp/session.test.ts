import { describe, expect, test } from "bun:test";
import { z } from "zod";

import type { Catalog, Command } from "../../src/protocol/methods";
import { AcpRpc, spawnTransport } from "../../src/providers/acp/rpc";
import { AcpSession } from "../../src/providers/acp/session";
import { versionAtLeast } from "../../src/providers/shared/environment";
import { ENV, Sink, turnOf } from "../support/provider";
import { settle } from "../support/wait";
import { acpSpec, MockAcpPeer } from "./support";

describe("AcpSession", () => {
  test("handshakes cleanly, preserves usage_update context on finish and persists sessionId",
    async () => {
      const catalogs: Catalog[] = [];
      const commands: Command[][] = [];
      const peer = new MockAcpPeer((packet, server) => {
        if (packet.method === "initialize") {
          server.reply(packet.id, {
            protocolVersion: 1,
            agentInfo: { name: "Antigravity ACP Server", version: "1.5.18" },
            agentCapabilities: {
              promptCapabilities: { image: true },
              sessionCapabilities: { resume: {}, close: {} },
              _meta: { antigravity: { tier: "Google AI Pro", systemPrompt: { append: true } } },
            },
          });
          return;
        }
        if (packet.method === "session/new") {
          server.reply(packet.id, {
            sessionId: "agy-sess-1",
            configOptions: [
              {
                id: "model",
                category: "model",
                currentValue: "gemini-4-neon",
                options: [{ value: "gemini-4-neon", name: "Gemini 4 Neon" }],
              },
              {
                id: "thought_level",
                category: "thought_level",
                currentValue: "medium",
                options: [
                  { value: "low", name: "Low" },
                  { value: "medium", name: "Medium" },
                  { value: "high", name: "High" },
                ],
              },
            ],
            modes: {
              currentModeId: "default",
              availableModes: [{ id: "default", name: "Default" }, { id: "auto", name: "Auto" }],
            },
          });
          return;
        }
        if (packet.method === "session/prompt") {
          server.update("agy-sess-1", {
            sessionUpdate: "available_commands_update",
            availableCommands: [{ name: "fix", description: "Fix errors" }],
          });
          server.update("agy-sess-1", {
            sessionUpdate: "agent_thought_chunk",
            content: { type: "text", text: "Checking file..." },
          });
          server.update("agy-sess-1", {
            sessionUpdate: "tool_call",
            toolCallId: "t1",
            title: "Edit src/a.ts",
            kind: "edit",
            status: "in_progress",
            locations: [{ path: "src/a.ts" }],
          });
          server.update("agy-sess-1", {
            sessionUpdate: "tool_call_update",
            toolCallId: "t1",
            status: "completed",
            content: [{ type: "diff", path: "src/a.ts", oldText: "x\n", newText: "y\n" }],
          });
          server.update("agy-sess-1", {
            sessionUpdate: "agent_message_chunk",
            content: { type: "text", text: "Done " },
          });
          server.update("agy-sess-1", {
            sessionUpdate: "agent_message_chunk",
            content: { type: "text", text: "now." },
          });
          server.update("agy-sess-1", {
            sessionUpdate: "session_info_update",
            title: "Fix src/a.ts",
          });
          server.update("agy-sess-1", {
            sessionUpdate: "usage_update",
            used: 4200,
            size: 200_000,
            cost: { amount: 0.02, currency: "USD" },
          });
          server.reply(packet.id, {
            stopReason: "end_turn",
            usage: { inputTokens: 3000, outputTokens: 1200 },
          });
          return;
        }
        if (packet.method === "session/close") {
          server.reply(packet.id, {});
        }
      });

      const sink = new Sink();
      const session = new AcpSession(acpSpec(), sink, {
        providerId: "antigravity",
        providerName: "Google Antigravity",
        suspendedUrl: "https://example.com/appeal",
        stopMs: 50,
        launch: async () => await Promise.resolve({
          command: "agy",
          args: ["acp"],
          env: ENV,
          transport: () => peer.transport,
        }),
        sessionMeta: () => ({ antigravity: { systemPrompt: { append: "Koyo markdown links." } } }),
        onCatalog: (_cwd, catalog) => {
          catalogs.push(catalog);
        },
        onCommands: (_cwd, list) => {
          commands.push(list);
        },
      });

      session.start(turnOf("Edit src/a.ts"));
      await sink.finished;

      const initReq = peer.received.find((packet) => packet.method === "initialize");
      expect(initReq?.params).toMatchObject({
        protocolVersion: 1,
        clientCapabilities: { fs: { readTextFile: false, writeTextFile: false }, terminal: false },
        clientInfo: { name: "koyo", title: "Koyo" },
      });
      const newReq = peer.received.find((packet) => packet.method === "session/new");
      expect(newReq?.params).toMatchObject({
        cwd: "/work/demo",
        _meta: { antigravity: { systemPrompt: { append: "Koyo markdown links." } } },
      });

      expect(sink.of("session.ready")).toEqual([{
        type: "session.ready",
        mode: "ask",
        model: "gemini-4-neon",
        sessionId: "agy-sess-1",
      }]);
      expect(sink.of("thread.title")).toEqual([{ type: "thread.title", title: "Fix src/a.ts" }]);
      expect(sink.of("item.appended").map((ev) => ev.text)).toEqual([
        "Checking file...",
        "Done ",
        "now.",
      ]);
      expect(sink.of("turn.finished")[0]).toMatchObject({
        outcome: "completed",
        failure: null,
        usage: {
          inputTokens: 3000,
          outputTokens: 1200,
          contextTokens: 4200,
          contextWindow: 200_000,
          costUsd: 0.02,
        },
      });
      expect(catalogs[0]?.models.map((model) => model.id)).toEqual(["gemini-4-neon"]);
      expect(commands[0]).toEqual([{ name: "fix", description: "Fix errors", argumentHint: null }]);

      await session.close();
      expect(peer.received.some((packet) => packet.method === "session/close")).toBe(true);
    });

  test("handles live configure, reopen on null reset, steering and interrupt aborting permissions",
    async () => {
      let promptCount = 0;
      const peer = new MockAcpPeer((packet, server) => {
        if (packet.method === "initialize") {
          server.reply(packet.id, {
            protocolVersion: 1,
            agentInfo: { name: "agy", version: "1.5.2" },
            agentCapabilities: { sessionCapabilities: { resume: {} } },
          });
          return;
        }
        if (packet.method === "session/new") {
          server.reply(packet.id, {
            sessionId: "s-live",
            configOptions: [
              {
                id: "model",
                category: "model",
                currentValue: "gemini-4-neon",
                options: [
                  { value: "gemini-4-neon", name: "Gemini 4 Neon" },
                  { value: "gemini-4-carbon", name: "Gemini 4 Carbon" },
                ],
              },
              {
                id: "thought_level",
                category: "thought_level",
                currentValue: "medium",
                options: [{ value: "medium", name: "Medium" }, { value: "high", name: "High" }],
              },
            ],
            modes: {
              currentModeId: "default",
              availableModes: [{ id: "default", name: "Default" }, { id: "auto", name: "Auto" }],
            },
          });
          return;
        }
        if (packet.method === "session/set_config_option" || packet.method === "session/set_mode") {
          server.reply(packet.id, {});
          return;
        }
        if (packet.method === "session/prompt") {
          promptCount += 1;
          if (promptCount === 1) {
            server.send({
              jsonrpc: "2.0",
              id: "perm-1",
              method: "session/request_permission",
              params: {
                sessionId: "s-live",
                toolCall: { toolCallId: "tc-1", title: "Run build", kind: "execute" },
                options: [{ optionId: "allow", name: "Allow", kind: "allow_once" }],
              },
            });
          } else {
            server.reply(packet.id, { stopReason: "end_turn" });
            const firstPrompt = server.received.find((entry) => entry.method === "session/prompt");
            server.reply(firstPrompt?.id, { stopReason: "end_turn" });
          }
        }
      });

      const sink = new Sink();
      const session = new AcpSession(acpSpec(), sink, {
        providerId: "antigravity",
        providerName: "Google Antigravity",
        suspendedUrl: null,
        stopMs: 50,
        supportsSteering: (init) => versionAtLeast(init.agentInfo?.version, 1, 5, 0),
        launch: async () => await Promise.resolve({
          command: "agy",
          args: ["acp"],
          env: ENV,
          transport: () => peer.transport,
        }),
      });

      session.start(turnOf("Run the build"));
      await settle();
      expect(sink.asked).toHaveLength(1);
      expect(session.steer(turnOf("Too early while waiting"))).toBe(false);
      sink.asked[0]?.answer({ kind: "approval", decision: "allow", message: null });
      await settle();
      expect(session.steer(turnOf("Also check warnings"))).toBe(true);
      await sink.finished;

      expect(session.configure({
        model: "gemini-4-carbon",
        effort: "high",
        permission: "auto",
      })).toBe("applied");
      await settle();
      const configCalls = peer.received.filter((entry) =>
        entry.method === "session/set_config_option");
      expect(configCalls.map((call) => call.params)).toEqual([
        { sessionId: "s-live", configId: "model", value: "gemini-4-carbon" },
        { sessionId: "s-live", configId: "thought_level", value: "high" },
      ]);
      expect(peer.received.find((entry) => entry.method === "session/set_mode")?.params)
        .toEqual({ sessionId: "s-live", modeId: "auto" });
      expect(session.configure({ model: null })).toBe("reopen");
      await session.close();
    });

  test("suppresses replayed tools on session/load and aborts pending permission on interrupt",
    async () => {
      let promptId: number | string | undefined;
      const peer = new MockAcpPeer((packet, server) => {
        if (packet.method === "initialize") {
          server.reply(packet.id, {
            protocolVersion: 1,
            agentCapabilities: { loadSession: true },
          });
          return;
        }
        if (packet.method === "session/load") {
          server.update("old-1", {
            sessionUpdate: "tool_call",
            toolCallId: "old-tc",
            title: "Old tool",
            kind: "read",
            status: "completed",
          });
          server.reply(packet.id, {});
          return;
        }
        if (packet.method === "session/prompt") {
          promptId = packet.id;
          server.send({
            jsonrpc: "2.0",
            id: "perm-stop",
            method: "session/request_permission",
            params: {
              sessionId: "old-1",
              toolCall: { toolCallId: "tc-live", title: "Run shell", kind: "execute" },
              options: [{ optionId: "allow", name: "Allow", kind: "allow_once" }],
            },
          });
          return;
        }
        if (packet.method === "session/cancel") {
          server.reply(promptId, { stopReason: "cancelled" });
        }
      });

      const sink = new Sink();
      const session = new AcpSession(acpSpec({ sessionId: "old-1", resume: true }), sink, {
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
      await settle();
      expect(sink.of("item.started")).toEqual([]);
      expect(sink.asked).toHaveLength(1);
      await session.interrupt();
      await sink.finished;
      await settle();
      const permReply = peer.received.find((entry) => entry.id === "perm-stop");
      expect(permReply?.result).toEqual({ outcome: { outcome: "cancelled" } });
      expect(sink.of("turn.finished")[0]).toMatchObject({ outcome: "interrupted", failure: null });
      await session.close();
    });

  test("falls back cleanly when session/resume fails and classifies -32000 auth errors",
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
          server.replyError(packet.id, -32002, "Session expired");
          return;
        }
        if (packet.method === "session/new") {
          server.reply(packet.id, { sessionId: "fresh-2" });
          return;
        }
        if (packet.method === "session/prompt") {
          server.replyError(packet.id, -32000, "Authentication required");
        }
      });

      const sink = new Sink();
      const session = new AcpSession(acpSpec({ sessionId: "old-1", resume: true }), sink, {
        providerId: "antigravity",
        providerName: "Google Antigravity",
        suspendedUrl: "https://example.com/appeal",
        stopMs: 50,
        launch: async () => await Promise.resolve({
          command: "agy",
          args: ["acp"],
          env: ENV,
          transport: () => peer.transport,
        }),
      });

      session.start(turnOf("Hello"));
      await sink.finished;

      expect(sink.of("notice")).toHaveLength(1);
      expect(sink.of("session.ready")[0]?.sessionId).toBe("fresh-2");
      expect(sink.of("turn.finished")[0]).toMatchObject({
        outcome: "failed",
        failure: { kind: "auth" },
      });
      await session.close();
    });
});

describe("AcpRpc over real stdio pipes", () => {
  test("exchanges JSON-RPC NDJSON with a child process and terminates its group", async () => {
    const script = [
      "read line",
      'echo \'{"jsonrpc":"2.0","id":1,"result":{"ok":true}}\'',
    ].join("; ");
    const transport = spawnTransport({
      command: "/bin/sh",
      args: ["-c", script],
      cwd: process.cwd(),
      env: { PATH: "/usr/bin:/bin" },
    }, "Test ACP");
    const rpc = new AcpRpc(transport);
    const result = await rpc.request("ping", {}, z.object({ ok: z.boolean() }), 5_000);
    expect(result).toEqual({ ok: true });
    await rpc.close();
  });
});
