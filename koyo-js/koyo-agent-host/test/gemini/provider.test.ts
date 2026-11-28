import { join } from "node:path";

import { afterEach, describe, expect, test } from "bun:test";

import { HostError } from "../../src/protocol/wire";
import type { AcpLaunch } from "../../src/providers/acp/handshake";
import {
  findGemini,
  GEMINI_INSTALL,
  GEMINI_NAME,
  GEMINI_SIGN_IN,
  GeminiCliProvider,
  type GeminiDeps,
} from "../../src/providers/gemini/provider";
import { DEFAULT_CONFIG } from "../../src/providers/provider";
import { acpSpec, MockAcpPeer, type RpcPacket } from "../acp/support";
import { ENV, Sink, turnOf } from "../support/provider";
import { makeExecutable, removeScratch, scratch } from "../support/scratch";

afterEach(removeScratch);

function makeGeminiPeer(
  options: { readonly signedOut?: boolean; readonly onPacket?: (packet: RpcPacket) => void } = {},
): MockAcpPeer {
  return new MockAcpPeer((packet, peer) => {
    options.onPacket?.(packet);
    switch (packet.method ?? "") {
      case "initialize": {
        peer.reply(packet.id, {
          protocolVersion: 1,
          agentInfo: { name: "gemini-cli", version: "0.9.1" },
          agentCapabilities: { promptCapabilities: { image: true }, loadSession: true },
          authMethods: [{ id: "oauth-business", name: "Enterprise" }],
        });
        return;
      }
      case "session/new": {
        if (options.signedOut === true) {
          peer.replyError(packet.id, -32000, "Authentication required");
          return;
        }
        peer.reply(packet.id, {
          sessionId: "gem-1",
          models: {
            currentModelId: "gemini-2.5-pro",
            availableModels: [
              { modelId: "gemini-2.5-pro", name: "Gemini 2.5 Pro" },
              { modelId: "gemini-2.5-flash", name: "Gemini 2.5 Flash" },
            ],
          },
        });
        return;
      }
      case "session/prompt": {
        peer.update("gem-1", {
          sessionUpdate: "agent_message_chunk",
          content: { type: "text", text: "Hello from Gemini CLI" },
        });
        peer.reply(packet.id, { stopReason: "end_turn" });
        return;
      }
      default: {
        peer.reply(packet.id, {});
      }
    }
  });
}

function makeProvider(
  peerFactory: (launch: AcpLaunch, cwd: string) => MockAcpPeer,
  overrides: Partial<GeminiDeps> = {},
): GeminiCliProvider {
  return new GeminiCliProvider({
    environment: async () => await Promise.resolve(ENV),
    find: () => "/opt/homebrew/bin/gemini",
    version: async () => await Promise.resolve("0.9.1"),
    transport: (launch, cwd) => peerFactory(launch, cwd).transport,
    stopMs: 200,
    ...overrides,
  });
}

describe("GeminiCliProvider", () => {
  test("findGemini discovers binary via setting, PATH, or extra paths", () => {
    const dir = scratch();
    const bin = makeExecutable(join(dir, ".local", "bin", "gemini"));
    expect(findGemini(null, { HOME: dir, PATH: "" })).toBe(bin);
    expect(findGemini(bin, { HOME: "/nonexistent", PATH: "" })).toBe(bin);
  });

  test("reports missing, signed_out, and ready states with catalog models", async () => {
    const missing = makeProvider(() => makeGeminiPeer(), { find: () => {} });
    expect(await missing.status(false)).toMatchObject({
      provider: "gemini",
      name: GEMINI_NAME,
      state: "missing",
      installCommand: GEMINI_INSTALL,
      signInCommand: GEMINI_SIGN_IN,
    });

    const signedOut = makeProvider(() => makeGeminiPeer({ signedOut: true }));
    expect(await signedOut.status(false)).toMatchObject({
      state: "signed_out",
      signInCommand: GEMINI_SIGN_IN,
    });

    const launches: AcpLaunch[] = [];
    const ready = makeProvider((launch) => {
      launches.push(launch);
      return makeGeminiPeer();
    });
    const report = await ready.status(false);
    expect(report).toMatchObject({
      state: "ready",
      version: "0.9.1",
      authMethod: "oauth-business",
    });
    expect(launches[0]?.args).toEqual(["--acp"]);

    const cat = await ready.catalog("/work/demo", false);
    expect(cat.defaultModel).toBe("gemini-2.5-pro");
    expect(cat.models.map((model) => model.id)).toEqual(["gemini-2.5-pro", "gemini-2.5-flash"]);
  });

  test("runs session with --acp and koyo mcp, invalidates cache on geminiPath change", async () => {
    const packets: RpcPacket[] = [];
    let probes = 0;
    const provider = makeProvider(() => {
      probes += 1;
      return makeGeminiPeer({
        onPacket: (packet) => {
          packets.push(packet);
        },
      });
    });

    await provider.status(false);
    provider.setConfig({ ...DEFAULT_CONFIG, geminiPath: "/custom/bin/gemini" });
    await provider.status(false);
    expect(probes).toBe(2);

    const sink = new Sink();
    const session = provider.open(acpSpec({ koyoTools: "/usr/local/bin/koyo" }), sink);
    session.start(turnOf("hi"));
    await sink.finished;
    expect(sink.of("turn.finished")[0]?.outcome).toBe("completed");
    const sessionNew = packets.findLast((packet) => packet.method === "session/new");
    expect(sessionNew?.params?.["mcpServers"]).toEqual([{
      name: "koyo",
      command: "/usr/local/bin/koyo",
      args: ["mcp"],
      env: [{ name: "KOYO_CHAT", value: acpSpec().threadId }],
    }]);
    await session.close();

    expect(await provider.title()).toBeUndefined();
    expect(provider.entryBefore()).rejects.toThrow(HostError);
    expect(provider.filesAt()).rejects.toThrow(HostError);
    expect(provider.restoreFiles()).rejects.toThrow(HostError);
  });
});
