import type { Env } from "../../src/providers/shared/environment";
import { type AsHost, type Given, givenOver, NOTHING } from "../../src/providers/shared/given";
import type { Harness } from "../../src/providers/shared/harnesses";

/**
 * A lookup that finds the harness at `executable`, at `version`, run in the login environment
 * it's asked under, with nothing given over it.
 */
export function harnessAt(
  executable: string,
  version: string | null = null,
): (env: Env) => Promise<Harness> {
  return async (env) => await Promise.resolve({ executable, version, given: NOTHING, env });
}

/**
 * A lookup that finds the harness at `executable`, at `version`, run in the login environment
 * it's asked under with what `given` gives over it, and on a host what `host` gives of Koyo's
 * copies, as `Harnesses` runs one.
 */
export function harnessGiven(
  executable: string,
  version: string | null,
  given: () => Given,
  host?: AsHost,
): (env: Env) => Promise<Harness> {
  return async (env) => {
    const now = given();
    const runs = { executable, version, given: now, env: givenOver(env, host, now) };
    return await Promise.resolve(runs);
  };
}

/** A lookup that finds the harness nowhere. */
export async function nowhere(): Promise<undefined> {
  await Promise.resolve();
  return undefined;
}
