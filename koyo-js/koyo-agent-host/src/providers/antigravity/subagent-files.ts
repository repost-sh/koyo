import { readdir } from "node:fs/promises";
import { join } from "node:path";

import { z } from "zod";

import { parsedJson, readText, statOptional } from "../shared/files";
import type { TrackedAgent } from "./agents";

const SubagentFileSchema = z.object({
  conversationId: z.string().min(1),
  state: z.string().optional(),
  spawnStepIndex: z.number().int().nonnegative().optional(),
  subagentDescriptor: z.object({
    typeName: z.string().optional(),
    role: z.string().optional(),
  }).optional(),
});

/** Parsed local snapshot of one `.system_generated/subagents/<id>.json` record. */
export interface LocalSubagentFile {
  readonly conversationId: string;
  readonly role: string | null;
  readonly typeName: string | null;
  readonly state: "alive" | "killed";
  readonly spawnStepIndex: number;
}

interface CachedSubagentFile {
  readonly mtimeMs: number;
  readonly size: number;
  readonly entry: LocalSubagentFile | null;
}

/**
 * Scans `<brainDir>/.system_generated/subagents/*.json` with `(mtimeMs, size)` caching to resolve
 * child conversation ids, roles, and live states that `agy acp` omits from `invoke_subagent`.
 */
export class SubagentDirectory {
  readonly #cache = new Map<string, CachedSubagentFile>();
  #lastSorted: LocalSubagentFile[] = [];

  /** Returns all valid subagent descriptors in spawn order. */
  async collect(brainDir: string): Promise<LocalSubagentFile[]> {
    const dir = join(brainDir, ".system_generated", "subagents");
    const files = await listJsonFiles(dir);
    const active = new Set(files);
    let changed = false;
    for (const cached of this.#cache.keys()) {
      if (!active.has(cached)) {
        this.#cache.delete(cached);
        changed = true;
      }
    }
    const results = await Promise.all(files.map(async (path) => await this.#read(path)));
    if (results.some((result) => result.changed)) {
      changed = true;
    }
    if (!changed) {
      return this.#lastSorted;
    }
    this.#lastSorted = results
      .map((result) => result.entry)
      .filter((entry): entry is LocalSubagentFile => entry !== null)
      .toSorted((left, right) => {
        const byStep = left.spawnStepIndex - right.spawnStepIndex;
        return byStep === 0 ? left.conversationId.localeCompare(right.conversationId) : byStep;
      });
    return this.#lastSorted;
  }

  async #read(
    path: string,
  ): Promise<{ readonly entry: LocalSubagentFile | null; readonly changed: boolean }> {
    const info = await statOptional(path);
    if (info === null) {
      const changed = this.#cache.delete(path);
      return { entry: null, changed };
    }
    const cached = this.#cache.get(path);
    if (cached?.mtimeMs === info.mtimeMs && cached.size === info.size) {
      return { entry: cached.entry, changed: false };
    }
    const raw = await readText(path);
    const entry = raw === null ? null : parseSubagentFile(raw);
    this.#cache.set(path, { mtimeMs: info.mtimeMs, size: info.size, entry });
    return { entry, changed: true };
  }
}

function parseSubagentFile(raw: string): LocalSubagentFile | null {
  const parsed = SubagentFileSchema.safeParse(parsedJson(raw));
  if (!parsed.success) {
    return null;
  }
  const role = parsed.data.subagentDescriptor?.role?.trim() ?? "";
  const typeName = parsed.data.subagentDescriptor?.typeName?.trim() ?? "";
  return {
    conversationId: parsed.data.conversationId,
    role: role === "" ? null : role,
    typeName: typeName === "" ? null : typeName,
    state: parsed.data.state === "SUBAGENT_STATE_KILLED" ? "killed" : "alive",
    spawnStepIndex: parsed.data.spawnStepIndex ?? 0,
  };
}

async function listJsonFiles(dir: string): Promise<string[]> {
  try {
    const entries = await readdir(dir, { withFileTypes: true });
    return entries
      .filter((entry) => entry.isFile() && entry.name.endsWith(".json"))
      .map((entry) => join(dir, entry.name));
  } catch {
    return [];
  }
}

/** Matches a discovered subagent descriptor to the earliest unlinked `TrackedAgent`. */
export function matchUnlinkedAgent(
  agents: Iterable<TrackedAgent>,
  entry: LocalSubagentFile,
): TrackedAgent | undefined {
  const unlinked = [...agents].filter(
    (agent) => agent.kind === "subagent" && agent.conversationId === null,
  );
  if (entry.role !== null) {
    const exact = unlinked.find((agent) =>
      agent.expectedRole === entry.role
      && (entry.typeName === null || agent.expectedType === null
        || agent.expectedType === entry.typeName));
    if (exact !== undefined) {
      return exact;
    }
  }
  if (entry.typeName !== null) {
    const byType = unlinked.find((agent) => agent.expectedType === entry.typeName);
    if (byType !== undefined) {
      return byType;
    }
  }
  return unlinked[0];
}

/** Hooks passed to `SubagentReconciler` to link on-disk descriptors to `AntigravityObserver`. */
export interface SubagentReconcileHooks {
  readonly isDisposed: () => boolean;
  readonly getByConversation: (id: string) => TrackedAgent | undefined;
  readonly isSwarmConversation: (id: string) => boolean;
  readonly unlinkedAgents: () => Iterable<TrackedAgent>;
  readonly activeWorkflow: () => string | undefined;
  readonly spawnWorkflowChild: (workflow: string, entry: LocalSubagentFile) => void;
  readonly attach: (agent: TrackedAgent, conversationId: string) => void;
  readonly killTracked: (agent: TrackedAgent) => Promise<void>;
}

/** Tracks preexisting, unclaimed, and live on-disk subagent descriptors for one session. */
export class SubagentReconciler {
  readonly #dir = new SubagentDirectory();
  readonly #preexisting = new Map<string, LocalSubagentFile>();
  readonly #unclaimed = new Map<string, LocalSubagentFile>();
  readonly #hooks: SubagentReconcileHooks;
  #seeded = false;

  constructor(hooks: SubagentReconcileHooks) {
    this.#hooks = hooks;
  }

  /** Clears all cached descriptor state on session disposal. */
  clear(): void {
    this.#preexisting.clear();
    this.#unclaimed.clear();
    this.#seeded = false;
  }

  /** Marks `conversationId` as claimed or owned by a swarm worker. */
  claim(conversationId: string): void {
    this.#unclaimed.delete(conversationId);
  }

  /** Pops a previously discovered descriptor matching `agent`, if one arrived first. */
  takeMatching(agent: TrackedAgent): LocalSubagentFile | undefined {
    const match = [...this.#unclaimed.values()].find(
      (entry) => matchUnlinkedAgent([agent], entry) !== undefined,
    );
    if (match !== undefined) {
      this.#unclaimed.delete(match.conversationId);
    }
    return match;
  }

  /** Removes and returns a historical subagent revived by `send_message`, if present. */
  takePreexisting(conversationId: string): LocalSubagentFile | undefined {
    const old = this.#preexisting.get(conversationId);
    if (old !== undefined) {
      this.#preexisting.delete(conversationId);
    }
    return old;
  }

  /** Scans `brainDir` once and reconciles descriptors against active and pending subagents. */
  async scan(brainDir: string): Promise<void> {
    const entries = await this.#dir.collect(brainDir);
    if (this.#hooks.isDisposed()) {
      return;
    }
    if (!this.#seeded) {
      this.#seeded = true;
      for (const entry of entries) {
        if (this.#hooks.getByConversation(entry.conversationId) === undefined) {
          this.#preexisting.set(entry.conversationId, entry);
        }
      }
      return;
    }
    const kills: Promise<void>[] = [];
    for (const entry of entries) {
      const kill = this.#reconcile(entry);
      if (kill !== null) {
        kills.push(kill);
      }
    }
    if (kills.length > 0) {
      await Promise.all(kills);
    }
  }

  #reconcile(entry: LocalSubagentFile): Promise<void> | null {
    const tracked = this.#hooks.getByConversation(entry.conversationId);
    if (tracked !== undefined) {
      return entry.state === "killed" && tracked.running ? this.#hooks.killTracked(tracked) : null;
    }
    if (this.#preexisting.has(entry.conversationId)
      || this.#hooks.isSwarmConversation(entry.conversationId)) {
      return null;
    }
    const matched = matchUnlinkedAgent(this.#hooks.unlinkedAgents(), entry);
    if (matched !== undefined) {
      this.#hooks.attach(matched, entry.conversationId);
      return null;
    }
    const workflow = this.#hooks.activeWorkflow();
    if (workflow !== undefined) {
      this.#hooks.spawnWorkflowChild(workflow, entry);
      return null;
    }
    this.#unclaimed.set(entry.conversationId, entry);
    return null;
  }
}
