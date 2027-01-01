import { describe, expect, test } from "bun:test";

import type { AcpLaunch } from "../../src/providers/acp/handshake";
import { catalogFromAcp } from "../../src/providers/acp/mapping";
import { grokCatalog } from "../../src/providers/grok/catalog";
import {
  grokCliInstructions,
  grokIsSetUp,
  grokOwn,
  grokReport,
  setUpGrok,
} from "../../src/providers/grok/cli";
import {
  GROK_INSTALL,
  GROK_NAME,
  GROK_SIGN_IN,
  grokAuthMethod,
  grokSessionMeta,
} from "../../src/providers/grok/meta";
import { GROK_CAPABILITIES, GrokProvider } from "../../src/providers/grok/provider";
import {
  DEFAULT_CONFIG,
  type DriverEvent,
  type SessionSink,
  type SessionSpec,
} from "../../src/providers/provider";
import { MockAcpPeer, type RpcPacket } from "../acp/support";
import { harnessAt, nowhere } from "../support/harness";
import { PLACES } from "../support/places";
import { ENV } from "../support/provider";
import { scratch } from "../support/scratch";

const SAMPLE_OPTIONS = [
  {
    id: "model",
    category: "model",
    currentValue: "grok-4.7",
    options: [
      { value: "grok-4.7", name: "Grok 4.7" },
      { value: "grok-4.5", name: "Grok 4.5" },
    ],
  },
  {
    id: "reasoning_effort",
    category: "thought_level",
    currentValue: "xhigh",
    options: [
      { value: "xhigh", name: "Extra High" },
      { value: "high", name: "High" },
      { value: "medium", name: "Medium" },
      { value: "low", name: "Low" },
    ],
  },
];

const SAMPLE_MODELS = {
  currentModelId: "grok-4.7",
  availableModels: [
    {
      modelId: "grok-4.7",
      name: "Grok 4.7",
      _meta: {
        contextWindows: [256_000, 500_000],
        reasoningEfforts: [
          { value: "xhigh" },
          { value: "high" },
          { value: "medium" },
          { value: "low" },
        ],
      },
    },
    {
      modelId: "grok-4.5",
      name: "Grok 4.5",
      _meta: {
        contextWindows: [256_000],
        reasoningEfforts: [{ value: "high" }, { value: "medium" }, { value: "low" }],
      },
    },
  ],
};

interface PeerConfig {
  readonly signedOut?: boolean;
  readonly cachedToken?: boolean;
  readonly onPacket?: (packet: RpcPacket) => void;
  readonly onPrompt?: (packet: RpcPacket, peer: MockAcpPeer) => void;
}

function makePeer(config: PeerConfig = {}): MockAcpPeer {
  return new MockAcpPeer((packet, peer) => {
    config.onPacket?.(packet);
    switch (packet.method ?? "") {
      case "initialize": {
        peer.reply(packet.id, {
          protocolVersion: 1,
          agentInfo: { name: "grok", version: "1.0.122" },
          agentCapabilities: {
            loadSession: true,
            promptCapabilities: { image: true, embeddedContext: true },
            sessionCapabilities: { resume: {}, close: {} },
          },
          authMethods: config.cachedToken === true
            ? [{ id: "cached_token", name: "Cached token" }]
            : [{ id: "grok.com", name: "Grok Build" }],
        });
        return;
      }
      case "authenticate": {
        if (config.signedOut === true || config.cachedToken !== true) {
          peer.replyError(packet.id, -32000, "Authentication required");
          return;
        }
        peer.reply(packet.id, {
          _meta: { email: "dev@example.com", subscription_tier: "SuperGrok Heavy" },
        });
        return;
      }
      case "session/new": {
        if (config.signedOut === true || config.cachedToken !== true) {
          peer.replyError(packet.id, -32000, "Authentication required");
          return;
        }
        peer.reply(packet.id, {
          sessionId: "grok-session",
          configOptions: SAMPLE_OPTIONS,
          models: SAMPLE_MODELS,
        });
        return;
      }
      case "_x.ai/commands/list": {
        peer.reply(packet.id, {
          commands: [
            { name: "compact", description: "Compact history", input: null },
            { name: "deep-research", description: "Research", input: { hint: "<query>" } },
          ],
        });
        return;
      }
      case "_x.ai/session/fork": {
        peer.reply(packet.id, { newSessionId: "grok-fork-1" });
        return;
      }
      case "_x.ai/interject": {
        peer.reply(packet.id, { result: { status: "queued" } });
        return;
      }
      case "session/prompt": {
        if (config.onPrompt !== undefined) {
          config.onPrompt(packet, peer);
          return;
        }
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
  overrides: Partial<ConstructorParameters<typeof GrokProvider>[0]> = {},
): GrokProvider {
  return new GrokProvider({
    environment: async () => await Promise.resolve(ENV),
    onHost: false,
    harness: harnessAt("/usr/local/bin/grok", "1.0.122"),
    places: PLACES,
    transport: (launch, cwd) => peerFactory(launch, cwd).transport,
    stopMs: 200,
    ...overrides,
  });
}

function collectSink(): { readonly events: DriverEvent[]; readonly sink: SessionSink } {
  const events: DriverEvent[] = [];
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
      sync: () => {},
    },
  };
  return { events, sink };
}

describe("GrokProvider", () => {
  test("reports missing state on Mac and on remote hosts", async () => {
    const local = makeProvider(() => makePeer(), { harness: nowhere });
    expect(await local.status(false)).toMatchObject({
      provider: "grok",
      name: GROK_NAME,
      state: "missing",
      executable: null,
      installCommand: GROK_INSTALL,
      signInCommand: GROK_SIGN_IN,
    });
    const remote = makeProvider(() => makePeer(), { onHost: true, harness: nowhere });
    expect(await remote.status(false)).toMatchObject({
      state: "missing",
      message: "Koyo doesn't put SpaceXSI on hosts: its installer can't install the "
        + "version on the Mac this host was added from, only the latest.",
    });
  });

  test("treats a signed-out grok offering only grok.com as signed out", async () => {
    const packets: RpcPacket[] = [];
    const provider = makeProvider(() => makePeer({
      signedOut: true,
      onPacket: (packet) => {
        packets.push(packet);
      },
    }));
    expect(await provider.status(false)).toMatchObject({
      state: "signed_out",
      signInCommand: GROK_SIGN_IN,
    });
    expect(packets.some((packet) => packet.method === "authenticate")).toBe(false);
  });

  test("authenticates, reports account metadata, per-model efforts, and commands", async () => {
    const packets: RpcPacket[] = [];
    const launches: AcpLaunch[] = [];
    const provider = makeProvider((launch) => {
      launches.push(launch);
      return makePeer({
        cachedToken: true,
        onPacket: (packet) => {
          packets.push(packet);
        },
      });
    });
    const report = await provider.status(false);
    expect(report).toMatchObject({
      state: "ready",
      account: { email: "dev@example.com", plan: "SuperGrok Heavy" },
    });
    expect(launches[0]?.args).toEqual(["--no-auto-update", "agent", "--no-leader", "stdio"]);
    const catalog = await provider.catalog("/work/demo");
    expect(catalog.defaultModel).toBe("grok-4.7");
    expect(catalog.models).toMatchObject([
      {
        id: "grok-4.7",
        efforts: ["low", "medium", "high", "xhigh"],
        auto: true,
        contextWindows: [256_000, 500_000],
      },
      {
        id: "grok-4.5",
        efforts: ["low", "medium", "high"],
        auto: true,
        contextWindows: [],
      },
    ]);
    expect(catalog.commands).toEqual([
      { name: "compact", description: "Compact history", argumentHint: null },
      { name: "deep-research", description: "Research", argumentHint: "<query>" },
    ]);
  });

  test("maps fast flag per model in grokCatalog", () => {
    const catalog = catalogFromAcp({
      configOptions: [
        {
          id: "model",
          category: "model",
          currentValue: "grok-4.7",
          options: [
            { value: "grok-4.7", name: "Grok 4.7" },
            { value: "default", name: "Auto" },
          ],
        },
        {
          id: "fast",
          currentValue: "false",
          options: [{ value: "false", name: "Standard" }, { value: "true", name: "Fast" }],
        },
      ],
      legacyModels: {
        currentModelId: "grok-4.7",
        availableModels: [
          { modelId: "grok-4.7", name: "Grok 4.7", _meta: { modelOptions: [{ id: "fast" }] } },
          { modelId: "default", name: "Auto" },
        ],
      },
    }, grokCatalog);
    expect(catalog.models.map((m) => ({ id: m.id, fast: m.fast }))).toEqual([
      { id: "grok-4.7", fast: true },
      { id: "default", fast: false },
    ]);
  });

  test("syncs permission mode via _x.ai/yolo_mode_changed, plan via set_mode, forks, and steers",
    async () => {
      const packets: RpcPacket[] = [];
      let finishPrompt: (() => void) | undefined;
      const launches: AcpLaunch[] = [];
      const provider = makeProvider((launch) => {
        launches.push(launch);
        return makePeer({
          cachedToken: true,
          onPacket: (packet) => {
            packets.push(packet);
          },
          onPrompt: (packet, peer) => {
            finishPrompt = () => {
              peer.reply(packet.id, { stopReason: "end_turn" });
            };
          },
        });
      });
      expect(GROK_CAPABILITIES).toMatchObject({
        steer: true,
        resume: true,
        images: true,
        compact: true,
        plan: true,
        subagents: true,
        fork: true,
      });
      expect(await provider.fork("grok-session", "/work/demo")).toBe("grok-fork-1");
      const forkCall = packets.find((p) => p.method === "_x.ai/session/fork");
      expect(forkCall?.params).toEqual({
        sourceSessionId: "grok-session",
        sourceCwd: "/work/demo",
        newCwd: "/work/demo",
      });

      const { events, sink } = collectSink();
      const session = provider.open({
        threadId: "t-1",
        cwd: "/work/demo",
        sessionId: null,
        resume: false,
        resumeAt: null,
        model: "grok-4.7",
        effort: "high",
        fast: false,
        permission: "full_access",
        plan: true,
        contextWindow: 500_000,
        progress: false,
        instructions: true,
        koyoTools: null,
        additionalDirectories: [],
        brief: "environment",
      }, sink);
      const p1 = "0193a2f0-6c1e-7b3a-9f21-4d5e6f708191";
      const p2 = "0193a2f0-6c1e-7b3a-9f21-4d5e6f708192";
      session.start({ promptId: p1, text: "Hello", attachments: [], compact: false });
      await Bun.sleep(40);
      expect(packets.some((p) => p.method === "_x.ai/yolo_mode_changed"
        && JSON.stringify(p.params) === JSON.stringify({ yolo_mode: true, auto_mode: false })))
        .toBe(true);
      const planParams = JSON.stringify({ sessionId: "grok-session", modeId: "plan" });
      expect(packets.some((p) => p.method === "session/set_mode"
        && JSON.stringify(p.params) === planParams)).toBe(true);
      expect(launches.at(-1)?.args).toContain("--always-approve");
      const setModelParams = JSON.stringify({
        sessionId: "grok-session",
        modelId: "grok-4.7",
        _meta: { contextWindow: 500_000 },
      });
      expect(packets.some((p) => p.method === "session/set_model"
        && JSON.stringify(p.params) === setModelParams)).toBe(true);
      expect(session.steer({
        promptId: p2,
        text: "Focus on tests",
        attachments: [],
        compact: false,
      })).toBe(true);
      await Bun.sleep(20);
      const steerParams = JSON.stringify({
        sessionId: "grok-session",
        text: "Focus on tests",
      });
      expect(packets.some((p) => p.method === "_x.ai/interject"
        && JSON.stringify(p.params) === steerParams)).toBe(true);
      finishPrompt?.();
      await Bun.sleep(20);
      expect(events.some((e) => e.type === "turn.finished" && e.outcome === "completed"))
        .toBe(true);
      expect(session.configure({ contextWindow: 256_000 })).toBe("applied");
      await Bun.sleep(20);
      const shrinkParams = JSON.stringify({
        sessionId: "grok-session",
        modelId: "grok-4.7",
        _meta: { contextWindow: 256_000 },
      });
      expect(packets.some((p) => p.method === "session/set_model"
        && JSON.stringify(p.params) === shrinkParams)).toBe(true);
      expect(session.configure({ permission: "ask" })).toBe("reopen");
      await session.close();
    });

  test("sessionMeta respects instructions flag and includes brief", () => {
    const baseSpec: SessionSpec = {
      threadId: "t-1",
      cwd: "/work/demo",
      sessionId: null,
      resume: false,
      resumeAt: null,
      model: null,
      effort: null,
      fast: false,
      permission: "ask",
      plan: false,
      progress: false,
      instructions: false,
      koyoTools: null,
      additionalDirectories: [],
      brief: null,
    };
    expect(grokSessionMeta({ protocolVersion: 1 }, baseSpec)).toBeUndefined();
    const withBrief = grokSessionMeta(
      { protocolVersion: 1 },
      { ...baseSpec, brief: "environment" },
    );
    expect(typeof withBrief?.["rules"]).toBe("string");
    expect(String(withBrief?.["rules"])).toContain("<environment-setup>");
  });

  test("picks cached_token only when initialize offered it", () => {
    expect(grokAuthMethod({
      protocolVersion: 1,
      authMethods: [{ id: "cached_token", name: "Cached token" }],
    })).toBe("cached_token");
    expect(grokAuthMethod({
      protocolVersion: 1,
      authMethods: [{ id: "grok.com", name: "Grok Build" }],
    })).toBeNull();
  });

  test("CLI setup manages Koyo plugin and hooks report real Grok events", async () => {
    expect(grokOwn(DEFAULT_CONFIG).includes("--always-approve")).toBe(false);
    expect(grokCliInstructions({ ...DEFAULT_CONFIG, koyoTools: null })).toBeNull();
    const ran: string[][] = [];
    const bin = {
      executable: "/usr/local/bin/grok",
      env: ENV,
      run: async (args: readonly string[]) => {
        ran.push([...args]);
        return args[0] === "plugin" && args[1] === "list"
          ? await Promise.resolve(JSON.stringify([{ name: "koyo", enabled: true }]))
          : await Promise.resolve("");
      },
    };
    expect(await grokIsSetUp(bin)).toBe(true);
    const koyo = {
      program: "/Applications/Koyo.app/Contents/MacOS/koyo",
      dataDir: "/tmp/koyo",
      door: null,
    };
    await setUpGrok(true, koyo, scratch(), bin);
    expect(ran.some((args) => args[0] === "plugin" && args[1] === "install"
      && args[2] === "--trust")).toBe(true);
    expect(ran.some((args) => args[0] === "plugin" && args[1] === "enable"
      && args[2] === "koyo")).toBe(true);

    expect(grokReport("SessionStart", { sessionId: "s-1" }, DEFAULT_CONFIG, "ask")).toMatchObject({
      conversation: "s-1",
      state: "idle",
    });
    expect(grokReport("PreToolUse", { toolName: "koyo__tab_list" }, DEFAULT_CONFIG, "ask").output)
      .toBe(JSON.stringify({ decision: "allow" }));
    expect(grokReport("PreToolUse", { toolName: "koyo__tab_open" }, DEFAULT_CONFIG, "ask").output)
      .toBe("");
    expect(grokReport("PreToolUse", { toolName: "koyo__tab_open" }, DEFAULT_CONFIG, "auto").output)
      .toBe(JSON.stringify({ decision: "allow" }));
    const denied = grokReport(
      "PreToolUse",
      { toolName: "koyo__worktree_delete" },
      DEFAULT_CONFIG,
      "ask",
    );
    expect(denied.output).toContain("\"deny\"");
    const stopped = grokReport(
      "Stop",
      { sessionId: "s-1", lastAssistantMessage: "All done." },
      DEFAULT_CONFIG,
      "ask",
    );
    expect(stopped).toMatchObject({ state: "idle", said: "All done." });
  });
});
