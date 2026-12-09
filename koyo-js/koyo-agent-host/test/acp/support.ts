import { z } from "zod";

import type { AcpTransport } from "../../src/providers/acp/rpc";
import { AcpSession, type AcpSessionDeps } from "../../src/providers/acp/session";
import { antigravitySupportsSteering } from "../../src/providers/antigravity/meta";
import type { SessionSink, SessionSpec } from "../../src/providers/provider";
import type { ExitStatus } from "../../src/providers/shared/spawn";
import { PLACES } from "../support/places";
import { ENV } from "../support/provider";

const PacketSchema = z.object({
  id: z.union([z.int(), z.string()]).optional(),
  method: z.string().optional(),
  params: z.record(z.string(), z.unknown()).optional(),
  result: z.unknown().optional(),
  error: z.object({ code: z.int(), message: z.string() }).optional(),
});

export type RpcPacket = z.infer<typeof PacketSchema>;

/** In-memory bidirectional ACP peer implementing `AcpTransport` for unit tests. */
export class MockAcpPeer {
  readonly received: RpcPacket[] = [];
  readonly #dataListeners: ((chunk: Uint8Array) => void)[] = [];
  readonly #stderrListeners: ((text: string) => void)[] = [];
  readonly #exited = Promise.withResolvers<ExitStatus>();
  readonly #onClientMessage: (packet: RpcPacket, peer: MockAcpPeer) => void;
  closed = false;
  killed = false;

  constructor(onClientMessage: (packet: RpcPacket, peer: MockAcpPeer) => void) {
    this.#onClientMessage = onClientMessage;
  }

  get transport(): AcpTransport {
    return {
      write: (line) => {
        const packet = parsePacket(line);
        this.received.push(packet);
        queueMicrotask(() => {
          this.#onClientMessage(packet, this);
        });
      },
      onData: (listener) => {
        this.#dataListeners.push(listener);
      },
      onStderr: (listener) => {
        this.#stderrListeners.push(listener);
      },
      exited: this.#exited.promise,
      kill: () => {
        this.killed = true;
        this.exit(137);
      },
      close: async () => {
        this.closed = true;
        this.exit(0);
        await Promise.resolve();
      },
    };
  }

  send(payload: Record<string, unknown>): void {
    const bytes = new TextEncoder().encode(`${JSON.stringify(payload)}\n`);
    for (const listener of this.#dataListeners) {
      listener(bytes);
    }
  }

  reply(id: number | string | undefined, result: unknown): void {
    if (id !== undefined) {
      this.send({ jsonrpc: "2.0", id, result });
    }
  }

  replyError(id: number | string | undefined, code: number, message: string): void {
    if (id !== undefined) {
      this.send({ jsonrpc: "2.0", id, error: { code, message } });
    }
  }

  update(sessionId: string, update: Record<string, unknown>): void {
    this.send({ jsonrpc: "2.0", method: "session/update", params: { sessionId, update } });
  }

  exit(code: number): void {
    this.#exited.resolve({ code, signal: null, error: null });
  }
}

function parsePacket(line: string): RpcPacket {
  const parsed: unknown = JSON.parse(line);
  return PacketSchema.parse(parsed);
}

/** Default `SessionSpec` for ACP provider unit tests. */
export function acpSpec(change: Partial<SessionSpec> = {}): SessionSpec {
  return {
    threadId: "019a5c1e-7d42-7b3a-9c4e-1f2a3b4c5d6e",
    cwd: "/work/demo",
    sessionId: null,
    resume: false,
    resumeAt: null,
    model: null,
    effort: null,
    fast: false,
    permission: "ask",
    plan: false,
    koyoTools: null,
    progress: false,
    instructions: true,
    brief: null,
    ...change,
  };
}

/** The session `agyPeer` opens, unless its handshake names another. */
export const AGY_SESSION = "s-agy";

/** What `agyPeer` answers the handshake with, where a test needs more than the defaults. */
export interface AgyHandshake {
  /** The `agentCapabilities` of its `initialize` result. */
  readonly capabilities?: Record<string, unknown>;
  /** Its `session/new` result. */
  readonly opened?: Record<string, unknown>;
}

/** An agy that answers `initialize` and `session/new`, and everything after as `onTurn` does. */
export function agyPeer(
  onTurn: (packet: RpcPacket, peer: MockAcpPeer) => void,
  handshake: AgyHandshake = {},
): MockAcpPeer {
  return new MockAcpPeer((packet, peer) => {
    if (packet.method === "initialize") {
      peer.reply(packet.id, {
        protocolVersion: 1,
        agentInfo: { name: "Antigravity ACP Server", version: "1.5.20" },
        agentCapabilities: handshake.capabilities ?? { promptCapabilities: { image: true } },
      });
      return;
    }
    if (packet.method === "session/new") {
      peer.reply(packet.id, handshake.opened ?? { sessionId: AGY_SESSION });
      return;
    }
    onTurn(packet, peer);
  });
}

/** A session that talks to `peer` as Antigravity's does, but for `spec` and `deps`. */
export function agySession(
  peer: MockAcpPeer,
  sink: SessionSink,
  change: { readonly spec?: SessionSpec; readonly deps?: Partial<AcpSessionDeps> } = {},
): AcpSession {
  const opened = change.spec ?? acpSpec();
  return new AcpSession(opened, sink, {
    providerId: "antigravity",
    providerName: "Google Antigravity",
    suspendedUrl: null,
    stopMs: 1_000,
    place: PLACES.of(opened.cwd),
    supportsSteering: antigravitySupportsSteering,
    launch: async () => await Promise.resolve({
      command: "agy",
      args: ["acp"],
      env: ENV,
      transport: () => peer.transport,
    }),
    ...change.deps,
  });
}

/** The packets of `method` that `peer` was sent, in order. */
export function sent(peer: MockAcpPeer, method: string): RpcPacket[] {
  return peer.received.filter((packet) => packet.method === method);
}
