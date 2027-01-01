import { describe, expect, test } from "bun:test";
import { z } from "zod";

import type { Catalog, Command } from "../../src/protocol/methods";
import { AcpRpc, spawnTransport } from "../../src/providers/acp/rpc";
import { Sink, turnOf } from "../support/provider";
import { settle } from "../support/wait";
import { acpSpec, agyPeer, agySession, sent } from "./support";

describe("AcpSession", () => {
  test("handshakes cleanly, preserves usage_update context on finish and persists sessionId",
    async () => {
      const catalogs: Catalog[] = [];
      const commands: Command[][] = [];
      const peer = agyPeer((packet, server) => {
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
      }, {
        capabilities: {
          promptCapabilities: { image: true },
          sessionCapabilities: { resume: {}, close: {} },
          _meta: { antigravity: { tier: "Google AI Pro", systemPrompt: { append: true } } },
        },
        opened: {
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
            availableModes: [
              { id: "default", name: "Default" },
              { id: "accept-edits", name: "Accept edits" },
              { id: "auto", name: "Auto" },
              { id: "plan", name: "Plan" },
            ],
          },
        },
      });

      const sink = new Sink();
      const session = agySession(peer, sink, {
        deps: {
          suspendedUrl: "https://example.com/appeal",
          sessionMeta: () => ({
            antigravity: { systemPrompt: { append: "Koyo markdown links." } },
          }),
          onCatalog: (_cwd, catalog) => {
            catalogs.push(catalog);
          },
          onCommands: (_cwd, list) => {
            commands.push(list);
          },
        },
      });

      session.start(turnOf("Edit src/a.ts"));
      await sink.finished;

      expect(sent(peer, "initialize")[0]?.params).toMatchObject({
        protocolVersion: 1,
        clientCapabilities: {
          fs: { readTextFile: false, writeTextFile: false },
          terminal: false,
          elicitation: { form: {} },
        },
        clientInfo: { name: "koyo", title: "Koyo" },
      });
      expect(sent(peer, "session/new")[0]?.params).toMatchObject({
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
      expect(catalogs[0]?.models[0]?.auto).toBe(true);
      expect(commands[0]).toEqual([{ name: "fix", description: "Fix errors", argumentHint: null }]);

      await session.close();
      expect(sent(peer, "session/close")).not.toEqual([]);
    });

  test("handles live configure, reopen on null reset, steering and interrupt aborting permissions",
    async () => {
      const peer = agyPeer((packet, server) => {
        if (packet.method === "session/set_config_option" || packet.method === "session/set_mode") {
          server.reply(packet.id, {});
          return;
        }
        if (packet.method === "session/prompt") {
          const [original, steered] = sent(server, "session/prompt");
          if (steered === undefined) {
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
            server.reply(original?.id, { stopReason: "end_turn" });
            server.reply(steered.id, { stopReason: "end_turn" });
          }
        }
      }, {
        capabilities: { sessionCapabilities: { resume: {} } },
        opened: {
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
            availableModes: [
              { id: "default", name: "Default" },
              { id: "accept-edits", name: "Accept edits" },
              { id: "auto", name: "Auto" },
              { id: "plan", name: "Plan" },
            ],
          },
        },
      });

      const sink = new Sink();
      const session = agySession(peer, sink);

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
      expect(sent(peer, "session/set_config_option").map((call) => call.params)).toEqual([
        { sessionId: "s-live", configId: "model", value: "gemini-4-carbon" },
        { sessionId: "s-live", configId: "thought_level", value: "high" },
      ]);
      expect(sent(peer, "session/set_mode").map((call) => call.params))
        .toEqual([{ sessionId: "s-live", modeId: "auto" }]);
      expect(session.configure({ plan: true })).toBe("applied");
      await settle();
      expect(session.configure({ plan: false, permission: "accept_edits" })).toBe("applied");
      await settle();
      expect(sent(peer, "session/set_mode").map((call) => call.params)).toEqual([
        { sessionId: "s-live", modeId: "auto" },
        { sessionId: "s-live", modeId: "plan" },
        { sessionId: "s-live", modeId: "accept-edits" },
      ]);
      expect(session.configure({ model: null })).toBe("reopen");
      await session.close();
    });

  test("returns reopen when needsReopen triggers while updating live permission immediately",
    async () => {
      let promptCount = 0;
      const peer = agyPeer((packet, server) => {
        if (packet.method === "session/prompt") {
          promptCount += 1;
          if (promptCount === 2) {
            server.send({
              jsonrpc: "2.0",
              id: "perm-auto",
              method: "session/request_permission",
              params: {
                sessionId: "s-reopen",
                toolCall: { toolCallId: "tc-2", title: "Run cmd", kind: "execute" },
                options: [{ optionId: "allow", name: "Allow", kind: "allow_once" }],
              },
            });
          }
          server.reply(packet.id, { stopReason: "end_turn" });
        }
      }, { opened: { sessionId: "s-reopen" } });

      const sink = new Sink();
      const session = agySession(peer, sink, {
        deps: {
          needsReopen: (before, after) =>
            (before.permission === "full_access") !== (after.permission === "full_access"),
        },
      });
      session.start(turnOf("First"));
      await sink.finished;
      expect(session.configure({ permission: "full_access" })).toBe("reopen");
      session.start(turnOf("Second"));
      await settle();
      expect(sink.asked).toHaveLength(0);
      expect(peer.received.find((entry) => entry.id === "perm-auto")?.result)
        .toEqual({ outcome: { outcome: "selected", optionId: "allow" } });
      await session.close();
    });

  test("suppresses replayed tools on session/load and aborts pending permission on interrupt",
    async () => {
      const peer = agyPeer((packet, server) => {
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
          server.reply(sent(server, "session/prompt")[0]?.id, { stopReason: "cancelled" });
        }
      }, { capabilities: { loadSession: true } });

      const sink = new Sink();
      const session = agySession(peer, sink, {
        spec: acpSpec({ sessionId: "old-1", resume: true }),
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
      const peer = agyPeer((packet, server) => {
        if (packet.method === "session/resume") {
          server.replyError(packet.id, -32002, "Session expired");
          return;
        }
        if (packet.method === "session/prompt") {
          server.replyError(packet.id, -32000, "Authentication required");
        }
      }, {
        capabilities: { sessionCapabilities: { resume: {} } },
        opened: { sessionId: "fresh-2" },
      });

      const sink = new Sink();
      const session = agySession(peer, sink, {
        spec: acpSpec({ sessionId: "old-1", resume: true }),
        deps: { suspendedUrl: "https://example.com/appeal" },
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

  test("routes foreign-session session/update notifications to observer, not parent timeline",
    async () => {
      const forwarded: { readonly sessionId: string; readonly kind: string }[] = [];
      const peer = agyPeer((packet, server) => {
        if (packet.method === "session/prompt") {
          server.send({
            jsonrpc: "2.0",
            method: "session/update",
            params: {
              sessionId: "child-session-1",
              update: {
                sessionUpdate: "agent_message_chunk",
                content: { type: "text", text: "Subagent secret text" },
              },
            },
          });
          server.send({
            jsonrpc: "2.0",
            method: "session/update",
            params: {
              sessionId: "s-1",
              update: {
                sessionUpdate: "agent_message_chunk",
                content: { type: "text", text: "Parent reply." },
              },
            },
          });
          server.reply(packet.id, { stopReason: "end_turn" });
        }
      }, { opened: { sessionId: "s-1" } });

      const sink = new Sink();
      const session = agySession(peer, sink, {
        deps: {
          createObserver: () => ({
            onSession: () => {},
            onTool: () => false,
            onChildUpdate: (sessionId, update) => {
              forwarded.push({ sessionId, kind: update.sessionUpdate });
            },
            stopSubagent: () => {},
            dispose: () => {},
          }),
        },
      });

      session.start(turnOf("Run review"));
      await sink.finished;

      const textEvents = sink.of("item.appended").map((event) => event.text);
      expect(textEvents).toEqual(["Parent reply."]);
      expect(forwarded).toEqual([{ sessionId: "child-session-1", kind: "agent_message_chunk" }]);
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
