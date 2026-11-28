import { z } from "zod";

import type { AcpTransport } from "../../src/providers/acp/rpc";
import type { SessionSpec } from "../../src/providers/provider";
import type { ExitStatus } from "../../src/providers/shared/spawn";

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
    ...change,
  };
}
