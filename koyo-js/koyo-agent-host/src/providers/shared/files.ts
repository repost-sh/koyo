import { randomUUID } from "node:crypto";
import { mkdir, readFile, rename, writeFile } from "node:fs/promises";
import { dirname } from "node:path";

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
