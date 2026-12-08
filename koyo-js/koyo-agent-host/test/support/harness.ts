import type { Harness } from "../../src/providers/shared/harnesses";

/** A lookup that finds the harness at `executable`, at `version`. */
export function harnessAt(
  executable: string,
  version: string | null = null,
): () => Promise<Harness> {
  return async () => await Promise.resolve({ executable, version });
}

/** A lookup that finds the harness nowhere. */
export async function nowhere(): Promise<undefined> {
  await Promise.resolve();
  return undefined;
}
