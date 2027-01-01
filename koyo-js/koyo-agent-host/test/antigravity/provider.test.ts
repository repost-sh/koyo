import { describe, expect, test } from "bun:test";

import { HostError } from "../../src/protocol/errors";
import type { AcpLaunch } from "../../src/providers/acp/handshake";
import {
  ANTIGRAVITY_APPEAL_URL,
  ANTIGRAVITY_INSTALL,
  ANTIGRAVITY_NAME,
  ANTIGRAVITY_SIGN_IN,
  antigravityExtractLimits,
  extractAntigravityMeta,
} from "../../src/providers/antigravity/meta";
import {
  type AntigravityDeps,
  AntigravityProvider,
} from "../../src/providers/antigravity/provider";
import { DEFAULT_CONFIG } from "../../src/providers/provider";
import { acpSpec, MockAcpPeer, type RpcPacket } from "../acp/support";
import { harnessAt, nowhere } from "../support/harness";
import { PLACES } from "../support/places";
import { ENV, Sink, turnOf } from "../support/provider";

const SAMPLE_OPTIONS = [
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
    currentValue: "high",
    options: [
      { value: "low", name: "Low" },
      { value: "high", name: "High" },
      { value: "max", name: "Max" },
    ],
  },
];

interface PeerConfig {
  readonly version?: string;
  readonly tier?: string;
  readonly email?: string;
  readonly signedOut?: boolean;
  readonly systemPromptAppend?: boolean;
  readonly suspendedError?: string;
  readonly emitQuota?: boolean;
  readonly emitInteraction?: boolean;
  readonly onPacket?: (packet: RpcPacket) => void;
}

function makePeer(config: PeerConfig = {}): MockAcpPeer {
  const version = config.version ?? "1.5.19";
  return new MockAcpPeer((packet, peer) => {
    config.onPacket?.(packet);
    switch (packet.method ?? "") {
      case "initialize": {
        peer.reply(packet.id, {
          protocolVersion: 1,
          agentInfo: { name: "antigravity-acp", version },
          agentCapabilities: {
            promptCapabilities: { image: true },
            sessionCapabilities: { resume: {}, close: {} },
            _meta: {
              antigravity: {
                ...(config.tier === undefined ? {} : { tier: config.tier }),
                ...(config.email === undefined ? {} : { email: config.email }),
                systemPrompt: { append: config.systemPromptAppend === true },
              },
            },
          },
          authMethods: [{ id: "oauth-personal", name: "Google Account" }],
        });
        return;
      }
      case "authenticate": {
        if (config.signedOut === true) {
          peer.replyError(packet.id, -32000, "Authentication required");
          return;
        }
        peer.reply(packet.id, {});
        return;
      }
      case "session/new": {
        if (config.signedOut === true) {
          peer.replyError(packet.id, -32000, "Authentication required");
          return;
        }
        peer.reply(packet.id, {
          sessionId: "agy-sess-1",
          configOptions: SAMPLE_OPTIONS,
          modes: {
            currentModeId: "default",
            availableModes: [{ id: "default", name: "Default" }, { id: "auto", name: "Auto" }],
          },
        });
        peer.update("agy-sess-1", {
          sessionUpdate: "available_commands_update",
          availableCommands: [{ name: "plan", description: "Create a plan" }],
        });
        return;
      }
      case "session/close": {
        peer.reply(packet.id, {});
        return;
      }
      case "session/prompt": {
        if (config.suspendedError !== undefined) {
          peer.replyError(packet.id, -32001, config.suspendedError);
          return;
        }
        if (config.emitInteraction === true) {
          peer.send({
            jsonrpc: "2.0",
            id: 77,
            method: "session/request_permission",
            params: {
              sessionId: "agy-sess-1",
              toolCall: { toolCallId: "interaction_1", title: "Pick framework" },
              options: [
                {
                  optionId: "opt_a",
                  name: "React",
                  kind: "allow_once",
                  _meta: { "agy.security.warning": "Runs shell command" },
                },
                { optionId: "opt_b", name: "Solid", kind: "allow_once" },
              ],
            },
          });
        }
        if (config.emitQuota === true) {
          peer.update("agy-sess-1", {
            sessionUpdate: "usage_update",
            used: 1200,
            size: 1_000_000,
            _meta: {
              antigravity: {
                quota: {
                  "gemini-5h": { remaining_fraction: 0.75, reset_time: "2026-11-28T15:00:00Z" },
                },
              },
            },
          });
        }
        peer.update("agy-sess-1", {
          sessionUpdate: "agent_message_chunk",
          content: { type: "text", text: "Hello from Antigravity" },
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
  overrides: Partial<AntigravityDeps> = {},
): AntigravityProvider {
  return new AntigravityProvider({
    environment: async () => await Promise.resolve(ENV),
    onHost: false,
    harness: harnessAt("/usr/local/bin/agy", "1.5.19"),
    places: PLACES,
    prepareProfile: async () => {
      await Promise.resolve();
    },
    transport: (launch, cwd) => peerFactory(launch, cwd).transport,
    stopMs: 200,
    ...overrides,
  });
}

describe("AntigravityProvider", () => {
  test("reports missing state with install and sign-in commands when missing", async () => {
    const provider = makeProvider(() => makePeer(), { harness: nowhere });
    const report = await provider.status(false);
    expect(report).toMatchObject({
      provider: "antigravity",
      name: ANTIGRAVITY_NAME,
      state: "missing",
      executable: null,
      installCommand: ANTIGRAVITY_INSTALL,
      signInCommand: ANTIGRAVITY_SIGN_IN,
    });
    expect(await provider.catalog("/work/demo")).toEqual({
      models: [],
      commands: [],
      defaultMode: null,
      defaultModel: null,
    });
  });

  test("on a host is missing, and fails a turn, in words that say Koyo doesn't put it there",
    async () => {
      const provider = makeProvider(() => makePeer(), { onHost: true, harness: nowhere });
      const notOnHosts = "Koyo doesn't put Google Antigravity on hosts: its installer can't "
        + "install the version on the Mac this host was added from, only the latest.";
      expect(await provider.status(false)).toMatchObject({ state: "missing", message: notOnHosts });
      const sink = new Sink();
      provider.open(acpSpec(), sink).start(turnOf("hi"));
      await sink.finished;
      expect(sink.of("turn.finished")[0]?.failure).toMatchObject({
        message: "Google Antigravity isn't installed here. Koyo doesn't put it on hosts: its "
          + "installer can't install the version on the Mac this host was added from, only the "
          + "latest.",
      });
    });

  test("caches zero-inference probe, surfaces tier/email and warns < 1.5.1", async () => {
    let probes = 0;
    const provider = makeProvider(() => {
      probes += 1;
      return makePeer({ version: "1.5.0", tier: "Google AI Ultra", email: "user@example.com" });
    }, { harness: harnessAt("/usr/local/bin/agy", "1.5.0") });

    const first = await provider.status(false);
    const second = await provider.status(false);
    expect(probes).toBe(1);
    expect(first).toEqual(second);
    expect(first.state).toBe("ready");
    expect(first.version).toBe("1.5.0");
    expect(first.account).toEqual({ email: "user@example.com", plan: "Google AI Ultra" });
    expect(first.message).toContain("1.5.1");

    await provider.status(true);
    expect(probes).toBe(2);
  });

  test("detects -32000 auth error as signed_out without re-probing on catalog", async () => {
    let probes = 0;
    const provider = makeProvider(() => {
      probes += 1;
      return makePeer({ signedOut: true });
    });
    const report = await provider.status(false);
    expect(report).toMatchObject({
      state: "signed_out",
      version: "1.5.19",
      signInCommand: ANTIGRAVITY_SIGN_IN,
    });
    expect(await provider.catalog("/work/demo")).toEqual({
      models: [],
      commands: [],
      defaultMode: null,
      defaultModel: null,
    });
    expect(probes).toBe(1);
  });

  test("setConfig profile switch clears cache and prepares profile once", async () => {
    const launches: AcpLaunch[] = [];
    const prepared: string[] = [];
    const provider = makeProvider((launch) => {
      launches.push(launch);
      return makePeer();
    }, {
      prepareProfile: async (profile) => {
        prepared.push(profile.dir);
        await Promise.resolve();
      },
    });

    await provider.status(false);
    expect(launches[0]?.args).toEqual(["acp"]);
    expect(prepared).toEqual([]);

    provider.setConfig({
      ...DEFAULT_CONFIG,
      antigravityProfile: {
        id: "work",
        dir: "/tmp/profiles/work",
        authMethod: "oauth_personal",
        gcpProject: null,
        gcpLocation: null,
      },
    });
    await provider.status(false);
    await provider.catalog("/work/demo");
    expect(prepared).toEqual(["/tmp/profiles/work"]);
    expect(launches[1]?.args).toEqual([
      "acp",
      "--gemini-dir",
      "/tmp/profiles/work",
      "--app-data-dir",
      "antigravity-acp",
    ]);
    expect(launches[1]?.authMethodId).toBe("oauth-personal");
  });

  test("session injects koyo mcp, systemPrompt.append, quota and suspension", async () => {
    const packets: RpcPacket[] = [];
    const provider = makeProvider(() => makePeer({
      systemPromptAppend: true,
      emitQuota: true,
      emitInteraction: true,
      onPacket: (packet) => {
        packets.push(packet);
      },
    }));
    const sink = new Sink();
    const koyoTools = { command: "/usr/local/bin/koyo", args: ["mcp"] };
    const session = provider.open(acpSpec({ koyoTools }), sink);
    session.start(turnOf("hello"));
    await sink.finished;

    const sessionNew = packets.find((packet) => packet.method === "session/new");
    expect(sessionNew?.params?.["mcpServers"]).toEqual([{
      name: "koyo",
      command: "/usr/local/bin/koyo",
      args: ["mcp"],
      env: [{ name: "KOYO_CHAT", value: acpSpec().threadId }],
    }]);
    const metaText = JSON.stringify(sessionNew?.params?.["_meta"]);
    expect(metaText).toContain("Koyo shows your replies as Markdown");
    expect(metaText).toContain("Prefer Koyo's own tools");
    expect(metaText).toContain("koyo_<hex>");
    expect(sink.asked[0]?.payload.kind).toBe("question");
    sink.asked[0]?.answer({ kind: "question", answers: { "Pick framework": ["React"] } });

    const limits = sink.of("limits");
    expect(limits).toHaveLength(1);
    expect(limits[0]?.limits.provider).toBe("antigravity");
    expect(limits[0]?.limits.fiveHour?.utilization).toBeCloseTo(0.25, 5);
    expect(antigravityExtractLimits({
      antigravity: {
        quota: {
          "gemini-5h": { remaining_fraction: 0, reset_time: "2026-11-28T15:00:00Z" },
          "gemini-weekly": { remaining_fraction: 0.8, reset_time: "2026-12-02T00:00:00Z" },
        },
      },
    })).toMatchObject({ provider: "antigravity", status: "rejected", window: "five_hour" });
    await session.close();

    const suspendedProvider = makeProvider(() => makePeer({
      suspendedError: "403 PERMISSION_DENIED: Account suspended for Terms of Service violation.",
    }));
    const sink2 = new Sink();
    const session2 = suspendedProvider.open(acpSpec(), sink2);
    session2.start(turnOf("hi"));
    await sink2.finished;
    const finished = sink2.of("turn.finished")[0];
    expect(finished?.failure?.kind).toBe("suspended");
    expect(finished?.failure?.actionUrl).toBe(ANTIGRAVITY_APPEAL_URL);
    await session2.close();
  });

  test("session keeps koyo mcp and appends nothing while Koyo's instructions are off", async () => {
    const packets: RpcPacket[] = [];
    const provider = makeProvider(() => makePeer({
      systemPromptAppend: true,
      onPacket: (packet) => {
        packets.push(packet);
      },
    }));
    const sink = new Sink();
    const koyoTools = { command: "/usr/local/bin/koyo", args: ["mcp"] };
    const spec = acpSpec({ koyoTools, instructions: false });
    const session = provider.open(spec, sink);
    session.start(turnOf("hello"));
    await sink.finished;

    const sessionNew = packets.find((packet) => packet.method === "session/new");
    expect(sessionNew?.params?.["mcpServers"]).toHaveLength(1);
    expect(sessionNew?.params?.["_meta"]).toBeUndefined();
    await session.close();
  });

  test("session appends chat brief even while Koyo's instructions are off", async () => {
    const packets: RpcPacket[] = [];
    const provider = makeProvider(() => makePeer({
      systemPromptAppend: true,
      onPacket: (packet) => {
        packets.push(packet);
      },
    }));
    expect(provider.briefs).toBe(true);
    const sink = new Sink();
    const spec = acpSpec({ instructions: false, brief: "environment" });
    const session = provider.open(spec, sink);
    session.start(turnOf("set up env"));
    await sink.finished;

    const sessionNew = packets.find((packet) => packet.method === "session/new");
    const metaText = JSON.stringify(sessionNew?.params?.["_meta"]);
    expect(metaText).toContain("<environment-setup>");
    expect(metaText).not.toContain("Koyo shows your replies as Markdown");
    await session.close();
  });

  test("title is undefined and unsupported rewind/restore reject with conflict", async () => {
    const provider = makeProvider(() => makePeer());
    expect(await provider.title()).toBeUndefined();
    expect(provider.entryBefore()).rejects.toThrow(HostError);
    expect(provider.filesAt()).rejects.toThrow(HostError);
    expect(provider.restoreFiles()).rejects.toThrow(HostError);
  });

  test("launches with --dangerously-skip-permissions in full_access and reopens on mode boundary",
    async () => {
      const launches: AcpLaunch[] = [];
      const provider = makeProvider((launch) => {
        launches.push(launch);
        return makePeer();
      });
      const sink = new Sink();
      const session = provider.open(acpSpec({ permission: "full_access" }), sink);
      session.start(turnOf("run"));
      await sink.finished;
      expect(launches[0]?.args).toEqual(["acp", "--dangerously-skip-permissions"]);
      expect(session.configure({ permission: "full_access" })).toBe("applied");
      expect(session.configure({ permission: "auto" })).toBe("reopen");
      await session.close();
    });

  test("extractAntigravityMeta parses agy 1.5.19 boolean init tier and object session tier", () => {
    expect(extractAntigravityMeta({
      antigravity: { tier: true, systemPrompt: { append: true } },
    })).toEqual({ tier: undefined, email: undefined, systemPromptAppend: true });
    expect(extractAntigravityMeta({
      antigravity: {
        tier: {
          name: "Google AI Ultra",
          id: "g1-ultra-lite-tier",
          upgradeUri: "https://antigravity.google/g1-upgrade",
        },
      },
    })).toEqual({ tier: "Google AI Ultra", email: undefined, systemPromptAppend: false });
  });
});
