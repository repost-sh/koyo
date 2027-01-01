import { describe, expect, test } from "bun:test";

import type { AcpLaunch } from "../../src/providers/acp/handshake";
import { grokOwn } from "../../src/providers/grok/cli";
import {
  GROK_INSTALL,
  GROK_NAME,
  GROK_SIGN_IN,
  grokAuthMethod,
} from "../../src/providers/grok/meta";
import {
  GROK_CAPABILITIES,
  GrokProvider,
} from "../../src/providers/grok/provider";
import { DEFAULT_CONFIG } from "../../src/providers/provider";
import { MockAcpPeer, type RpcPacket } from "../acp/support";
import { harnessAt, nowhere } from "../support/harness";
import { PLACES } from "../support/places";
import { ENV } from "../support/provider";

const SAMPLE_OPTIONS = [
  {
    id: "model",
    category: "model",
    currentValue: "grok-4.7",
    options: [
      { value: "grok-4.7", name: "Grok 4.7" },
      { value: "grok-4.6", name: "Grok 4.6" },
    ],
  },
];

interface PeerConfig {
  readonly signedOut?: boolean;
  readonly cachedToken?: boolean;
  readonly onPacket?: (packet: RpcPacket) => void;
}

function makePeer(config: PeerConfig = {}): MockAcpPeer {
  return new MockAcpPeer((packet, peer) => {
    config.onPacket?.(packet);
    switch (packet.method ?? "") {
      case "initialize": {
        peer.reply(packet.id, {
          protocolVersion: 1,
          agentInfo: { name: "grok", version: "2.0.31" },
          agentCapabilities: {
            loadSession: true,
            promptCapabilities: { image: true },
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
        peer.reply(packet.id, {});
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
        });
        return;
      }
      case "session/close": {
        peer.reply(packet.id, {});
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
    harness: harnessAt("/usr/local/bin/grok", "2.0.31"),
    places: PLACES,
    transport: (launch, cwd) => peerFactory(launch, cwd).transport,
    stopMs: 200,
    ...overrides,
  });
}

describe("GrokProvider", () => {
  test("reports missing state with install and sign-in commands when missing", async () => {
    const provider = makeProvider(() => makePeer(), { harness: nowhere });
    const report = await provider.status(false);
    expect(report).toMatchObject({
      provider: "grok",
      name: GROK_NAME,
      state: "missing",
      executable: null,
      installCommand: GROK_INSTALL,
      signInCommand: GROK_SIGN_IN,
    });
  });

  test("on a host is missing in words that say Koyo doesn't put it there", async () => {
    const provider = makeProvider(() => makePeer(), { onHost: true, harness: nowhere });
    expect(await provider.status(false)).toMatchObject({
      state: "missing",
      message: "Koyo doesn't put SpaceXSI on hosts: its installer can't install the "
        + "version on the Mac this host was added from, only the latest.",
    });
  });

  test("treats a signed-out grok that offers only grok.com as signed out", async () => {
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

  test("authenticates with cached_token and headless meta when offered", async () => {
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
    expect(report.state).toBe("ready");
    expect(launches[0]?.args).toEqual(["--no-auto-update", "agent", "--no-leader", "stdio"]);
    expect(launches[0]?.args.includes("--always-approve")).toBe(false);
    const auth = packets.find((packet) => packet.method === "authenticate");
    expect(auth?.params).toMatchObject({
      methodId: "cached_token",
      _meta: { headless: true },
    });
    const catalog = await provider.catalog("/work/demo");
    expect(catalog.defaultModel).toBe("grok-4.7");
    expect(catalog.models.map((model) => model.id)).toEqual(["grok-4.7", "grok-4.6"]);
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
    expect(grokAuthMethod({
      protocolVersion: 1,
      authMethods: [{ id: "xai.api_key", name: "API key" }],
    })).toBeNull();
  });

  test("never starts its CLI with --always-approve", () => {
    expect(grokOwn(DEFAULT_CONFIG).includes("--always-approve")).toBe(false);
    expect(GROK_CAPABILITIES.fork).toBe(false);
    expect(GROK_CAPABILITIES.subagents).toBe(false);
  });
});
