import { readdir } from "node:fs/promises";
import { basename, join } from "node:path";

import type { Artifact } from "../../protocol/swarm";
import type { ToolCallPayload } from "../acp/schema";
import { fieldsOf, firstLine, head, text } from "../shared/bounds";
import { parsedJson, readText, statOptional } from "../shared/files";
import { ORCHESTRATOR_PLAN_PATH } from "./orchestrator";
import { antigravityPathOf, markdownHeading } from "./tools";

const CONTENT_BOUND = 64 * 1024;
const SKIP_DIRS = new Set([".system_generated", ".user_uploaded", "scratch"]);

interface ArtifactMeta {
  readonly summary: string | null;
  readonly userFacing: boolean;
  readonly requestFeedback: boolean;
}

interface CachedArtifact {
  readonly mtimeMs: number;
  readonly size: number;
  readonly meta: ArtifactMeta | undefined;
  readonly artifact: Artifact;
}

/** Tracks Antigravity artifacts written during a session and scans `<brainDir>` markdown files. */
export class ArtifactTracker {
  readonly #meta = new Map<string, ArtifactMeta>();
  readonly #cache = new Map<string, CachedArtifact>();
  #orchestratorPlan: Artifact | null = null;

  /** Stores the active Orchestrator execution plan as a virtual artifact for preview sheets. */
  setOrchestratorPlan(plan: string): void {
    const trimmed = plan.trim();
    if (trimmed === "") {
      return;
    }
    const content = head(trimmed, CONTENT_BOUND);
    this.#orchestratorPlan = {
      path: ORCHESTRATOR_PLAN_PATH,
      title: titleOf("orchestrator-plan.md", content, "Execution Plan"),
      summary: "Active Orchestrator execution plan",
      userFacing: true,
      requestFeedback: false,
      content,
    };
  }

  /** Records `ArtifactMetadata` from a `write_file` / `edit_file` tool call, if present. */
  noteTool(call: ToolCallPayload): boolean {
    const fields = fieldsOf(call.rawInput);
    const path = antigravityPathOf(fields);
    const rawMeta = fieldsOf(fields["ArtifactMetadata"]);
    if (path === undefined || Object.keys(rawMeta).length === 0) {
      return false;
    }
    this.#meta.set(path, {
      summary: text(rawMeta, "Summary") ?? null,
      userFacing: rawMeta["UserFacing"] !== false,
      requestFeedback: rawMeta["RequestFeedback"] === true,
    });
    return true;
  }

  /** Scans `brainDir` and tracked artifact paths, returning bounded Markdown artifacts. */
  async collect(brainDir: string): Promise<Artifact[]> {
    const paths = new Set<string>(this.#meta.keys());
    for (const found of await scanMarkdown(brainDir)) {
      paths.add(found);
    }
    for (const cachedPath of this.#cache.keys()) {
      if (!paths.has(cachedPath)) {
        this.#cache.delete(cachedPath);
      }
    }
    const loaded = await Promise.all(
      [...paths].toSorted().map(async (path) => await this.#read(path)),
    );
    const items = loaded.filter((item): item is Artifact => item !== null);
    return this.#orchestratorPlan === null ? items : [this.#orchestratorPlan, ...items];
  }

  async #read(path: string): Promise<Artifact | null> {
    const info = await statOptional(path);
    if (info === null) {
      this.#cache.delete(path);
      return null;
    }
    const toolMeta = this.#meta.get(path);
    const cached = this.#cache.get(path);
    if (cached?.mtimeMs === info.mtimeMs
      && cached.size === info.size
      && (toolMeta === undefined || cached.meta === toolMeta)) {
      return cached.artifact;
    }
    const [content, meta] = await Promise.all([
      readBounded(path),
      toolMeta === undefined ? readSidecarMeta(path) : Promise.resolve(toolMeta),
    ]);
    if (content === null) {
      this.#cache.delete(path);
      return null;
    }
    const artifact: Artifact = {
      path,
      title: titleOf(path, content, meta?.summary ?? null),
      summary: meta?.summary ?? null,
      userFacing: meta?.userFacing ?? true,
      requestFeedback: meta?.requestFeedback ?? false,
      content,
    };
    this.#cache.set(path, { mtimeMs: info.mtimeMs, size: info.size, meta, artifact });
    return artifact;
  }
}

async function scanMarkdown(dir: string): Promise<string[]> {
  try {
    const entries = await readdir(dir, { withFileTypes: true });
    const found: string[] = [];
    for (const entry of entries) {
      if (entry.name.startsWith(".") || SKIP_DIRS.has(entry.name)) {
        continue;
      }
      if (entry.isFile() && entry.name.toLowerCase().endsWith(".md")) {
        found.push(join(dir, entry.name));
      }
    }
    return found;
  } catch {
    return [];
  }
}

async function readBounded(path: string): Promise<string | null> {
  try {
    const raw = await Bun.file(path).slice(0, CONTENT_BOUND).text();
    return head(raw, CONTENT_BOUND);
  } catch {
    return null;
  }
}

async function readSidecarMeta(path: string): Promise<ArtifactMeta | undefined> {
  const raw = await readText(`${path}.metadata.json`);
  if (raw === null) {
    return undefined;
  }
  const fields = fieldsOf(parsedJson(raw));
  if (Object.keys(fields).length === 0) {
    return undefined;
  }
  return {
    summary: text(fields, "summary") ?? text(fields, "Summary") ?? null,
    userFacing: fields["userFacing"] !== false && fields["UserFacing"] !== false,
    requestFeedback: fields["requestFeedback"] === true || fields["RequestFeedback"] === true,
  };
}

function titleOf(path: string, content: string, summary: string | null): string {
  const heading = markdownHeading(content);
  if (heading !== undefined) {
    return firstLine(heading);
  }
  const trimmed = summary?.trim() ?? "";
  return trimmed === ""
    ? basename(path, ".md").replaceAll(/[-_]+/gu, " ")
    : firstLine(trimmed);
}
