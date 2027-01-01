import { randomUUID } from "node:crypto";
import { closeSync, fstatSync, openSync, readSync, realpathSync, statSync } from "node:fs";
import { mkdir, readFile, rename, stat, writeFile } from "node:fs/promises";
import { dirname } from "node:path";

import { constants, Database } from "bun:sqlite";

import { LineReader } from "../../lines";

/** How much of a file `linesOf` reads at a time. */
const CHUNK_BYTES = 1024 * 1024;

/**
 * What tells the file `path` leads to from another, and from itself changed: its device and
 * inode, its size and its modification time; nothing where there's none.
 */
export function stampOf(path: string): string | undefined {
  try {
    const { dev, ino, size, mtimeNs } = statSync(path, { bigint: true });
    return [dev, ino, size, mtimeNs].map(String).join(":");
  } catch {
    return undefined;
  }
}

/** Modification timestamp and byte size of `path`, or `null` when absent. */
export async function statOptional(
  path: string,
): Promise<{ readonly mtimeMs: number; readonly size: number } | null> {
  try {
    const info = await stat(path);
    return { mtimeMs: info.mtimeMs, size: info.size };
  } catch {
    return null;
  }
}

/** Byte size of `path`, or `null` when absent. */
export async function fileSize(path: string): Promise<number | null> {
  return (await statOptional(path))?.size ?? null;
}

/** The text of the file at `path`; `null` when it can't be read. */
export async function readText(path: string): Promise<string | null> {
  try {
    return await readFile(path, "utf8");
  } catch {
    return null;
  }
}

/** Puts `text` in the file at `path`, whole or not at all. */
export async function replaceFile(path: string, text: string): Promise<void> {
  await mkdir(dirname(path), { recursive: true });
  const partial = `${path}.${randomUUID()}.tmp`;
  await writeFile(partial, text, "utf8");
  await rename(partial, path);
}

/** Puts `text` in the file at `path` unless it holds it already. */
export async function keepFile(path: string, text: string): Promise<void> {
  if (await readText(path) !== text) {
    await replaceFile(path, text);
  }
}

/** `value` as the JSON a settings file holds: indented, with a last line end. */
export function settingsJson(value: unknown): string {
  return `${JSON.stringify(value, null, 2)}\n`;
}

/** `text` as JSON; `null` when it isn't JSON. */
export function parsedJson(text: string): unknown {
  try {
    return JSON.parse(text);
  } catch {
    return null;
  }
}

/** The lines of the file at `path` that a line end ends, read as they're asked for. */
export function* linesOf(path: string): Generator<string> {
  const fd = openSync(path, "r");
  try {
    const reader = new LineReader(fstatSync(fd).size);
    const chunk = Buffer.alloc(CHUNK_BYTES);
    let offset = 0;
    let read = readSync(fd, chunk, 0, CHUNK_BYTES, offset);
    while (read > 0) {
      offset += read;
      const said = reader.push(chunk.subarray(0, read));
      if (said.kind === "lines") {
        yield* said.lines;
      }
      read = readSync(fd, chunk, 0, CHUNK_BYTES, offset);
    }
  } finally {
    closeSync(fd);
  }
}

/** `path` with its links followed: as it is, when it isn't there. */
export function followed(path: string): string {
  try {
    return realpathSync(path);
  } catch {
    return path;
  }
}

/**
 * The row `query` finds for `param` in the SQLite database another program keeps at `path`;
 * `null` when it finds none. The connection may write: a read-only one can't open a database in
 * WAL mode with no log beside it, as its program leaves it once its last connection closes. It
 * keeps no log either, so that, closing last, it leaves the database as it found it.
 */
export function foreignRow(path: string, query: string, param: string): unknown {
  const db = new Database(path, { readwrite: true });
  db.fileControl(constants.SQLITE_FCNTL_PERSIST_WAL, 0);
  try {
    return db.query(query).get(param);
  } finally {
    db.close();
  }
}
