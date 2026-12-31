import { readdir, stat } from "node:fs/promises";
import { basename, join } from "node:path";

import type { Artifact } from "../../protocol/swarm";
import type { ToolCallPayload } from "../acp/schema";
import { fieldsOf, firstLine, head, text } from "../shared/bounds";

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

  /** Records `ArtifactMetadata` from a `write_file` / `edit_file` tool call, if present. */
  noteTool(call: ToolCallPayload): boolean {
    const fields = fieldsOf(call.rawInput);
    const path = text(fields, "Path") ?? text(fields, "TargetFile");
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
    return loaded.filter((item): item is Artifact => item !== null);
  }

  async #read(path: string): Promise<Artifact | null> {
    const info = await statOptional(path);
    if (info === null) {
      this.#cache.delete(path);
      return null;
    }
    const meta = this.#meta.get(path);
    const cached = this.#cache.get(path);
    if (cached?.mtimeMs === info.mtimeMs && cached.size === info.size && cached.meta === meta) {
      return cached.artifact;
    }
    const content = await readBounded(path);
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

async function statOptional(
  path: string,
): Promise<{ readonly mtimeMs: number; readonly size: number } | null> {
  try {
    const info = await stat(path);
    return { mtimeMs: info.mtimeMs, size: info.size };
  } catch {
    return null;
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

function titleOf(path: string, content: string, summary: string | null): string {
  for (const line of content.split("\n")) {
    const match = /^#\s+(.+)$/u.exec(line.trim());
    if (match?.[1] !== undefined && match[1].trim() !== "") {
      return firstLine(match[1].trim());
    }
  }
  const trimmed = summary?.trim() ?? "";
  return trimmed === ""
    ? basename(path, ".md").replaceAll(/[-_]+/gu, " ")
    : firstLine(trimmed);
}
