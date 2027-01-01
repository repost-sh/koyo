import { z } from "zod";

import type { Place } from "../../place/place";
import type { Command } from "../../protocol/methods";
import { within } from "../../time";
import {
  type AcpLaunch,
  authenticateAcp,
  closeAcpSession,
  createAcpSession,
  initializeAcp,
  openTransport,
} from "./handshake";
import { commandsOf } from "./mapping";
import { isAcpAuthError } from "./results";
import { AcpRpc } from "./rpc";
import {
  AvailableCommand,
  type InitializeResult,
  type Meta,
  type SessionNewResult,
} from "./schema";

const CommandsUpdateParams = z.object({
  update: z.object({
    sessionUpdate: z.literal("available_commands_update"),
    availableCommands: z.array(AvailableCommand),
  }),
});

/** Outcome of a zero-inference ACP probe (`initialize` + `session/new` + `session/close`). */
export type AcpProbeOutcome =
  | {
    readonly kind: "ready";
    readonly init: InitializeResult;
    readonly session: SessionNewResult;
    readonly commands: Command[];
  }
  | {
    readonly kind: "signed_out";
    readonly init: InitializeResult;
  };

const COMMANDS_GRACE_MS = 1_000;
const MOCK_COMMANDS_GRACE_MS = 25;

/** How a probe runs, and what it tells. */
export interface ProbeOptions {
  readonly label: string;
  /** The place of the folder it runs in. */
  readonly place: Place;
  readonly onMeta?: ((meta: Meta) => void) | undefined;
  readonly fetchCommands?: ((rpc: AcpRpc, sessionId: string) => Promise<Command[]>) | undefined;
  readonly withCommands?: boolean | undefined;
  readonly commandsGraceMs?: number | undefined;
}

/** Runs a zero-inference ACP probe to discover version, auth state, models and commands. */
export async function probeAcp(
  launch: AcpLaunch,
  cwd: string,
  options: ProbeOptions,
): Promise<AcpProbeOutcome> {
  let commands: Command[] = [];
  let resolveCommands: (() => void) | undefined;
  const gotCommands = new Promise<void>((resolve) => {
    resolveCommands = resolve;
  });
  const rpc = new AcpRpc(openTransport(launch, options.place, cwd, options.label), {
    onNotification: (method, params) => {
      if (method !== "session/update") {
        return;
      }
      const parsed = CommandsUpdateParams.safeParse(params);
      if (parsed.success) {
        commands = commandsOf(parsed.data.update.availableCommands);
        resolveCommands?.();
      }
    },
  });
  try {
    const init = await initializeAcp(rpc);
    forwardMeta(options.onMeta, init._meta, init.agentCapabilities?._meta);
    try {
      const authMeta = await authenticateAcp(rpc, launch, init);
      forwardMeta(options.onMeta, authMeta);
      const session = await createAcpSession(rpc, { cwd, mcpServers: [] });
      forwardMeta(options.onMeta, session._meta);
      if (commands.length === 0 && options.withCommands !== false) {
        commands = await resolveProbeCommands(
          { rpc, sessionId: session.sessionId, gotCommands, current: () => commands },
          {
            fetchCommands: options.fetchCommands,
            graceMs: options.commandsGraceMs
              ?? (launch.transport === undefined ? COMMANDS_GRACE_MS : MOCK_COMMANDS_GRACE_MS),
          },
        );
      }
      if (init.agentCapabilities?.sessionCapabilities?.close !== undefined) {
        await closeAcpSession(rpc, session.sessionId, options.label);
      }
      return { kind: "ready", init, session, commands };
    } catch (error) {
      if (isAcpAuthError(error)) {
        return { kind: "signed_out", init };
      }
      throw error;
    }
  } finally {
    await rpc.close();
  }
}

function forwardMeta(
  onMeta: ((meta: Meta) => void) | undefined,
  ...metas: readonly (Meta | undefined)[]
): void {
  if (onMeta === undefined) {
    return;
  }
  for (const meta of metas) {
    if (meta !== undefined) {
      onMeta(meta);
    }
  }
}

async function resolveProbeCommands(
  probe: {
    readonly rpc: AcpRpc;
    readonly sessionId: string;
    readonly gotCommands: Promise<void>;
    readonly current: () => Command[];
  },
  how: {
    readonly fetchCommands: ((rpc: AcpRpc, sessionId: string) => Promise<Command[]>) | undefined;
    readonly graceMs: number;
  },
): Promise<Command[]> {
  if (how.fetchCommands !== undefined) {
    return await how.fetchCommands(probe.rpc, probe.sessionId).catch(() => []);
  }
  if (how.graceMs <= 0) {
    return [];
  }
  await within(probe.gotCommands, how.graceMs);
  return probe.current();
}

/** Deduplicates and caches ACP probes by executable/profile key and working directory. */
export class AcpProbeCache {
  readonly #byKey = new Map<string, Promise<AcpProbeOutcome>>();
  readonly #byFolder = new Map<string, Promise<AcpProbeOutcome>>();
  readonly #signedOut = new Set<string>();

  /** Whether the latest completed probe for `key` reported `signed_out`. */
  isSignedOut(key: string): boolean {
    return this.#signedOut.has(key);
  }

  /** Returns a cached probe for `key`, or probes `cwd` when absent or `refresh` is true. */
  async get(
    key: string,
    cwd: string,
    refresh: boolean,
    run: () => Promise<AcpProbeOutcome>,
  ): Promise<AcpProbeOutcome> {
    const known = refresh ? undefined : this.#byKey.get(key);
    if (known !== undefined) {
      return await known;
    }
    const folderKey = `${key}\0${cwd}`;
    const running = this.#byFolder.get(folderKey);
    if (running !== undefined) {
      return await running;
    }
    const probing = run();
    this.#byFolder.set(folderKey, probing);
    this.#byKey.set(key, probing);
    try {
      const outcome = await probing;
      if (outcome.kind === "signed_out") {
        this.#signedOut.add(key);
      } else {
        this.#signedOut.delete(key);
      }
      return outcome;
    } catch (error) {
      if (this.#byKey.get(key) === probing) {
        this.#byKey.delete(key);
      }
      throw error;
    } finally {
      if (this.#byFolder.get(folderKey) === probing) {
        this.#byFolder.delete(folderKey);
      }
    }
  }

  /** Drops all cached probe results (called when path or profile configuration changes). */
  clear(): void {
    this.#byKey.clear();
    this.#signedOut.clear();
  }
}
