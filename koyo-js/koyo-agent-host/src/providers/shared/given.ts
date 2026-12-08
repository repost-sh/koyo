import { readFileSync } from "node:fs";

import { z } from "zod";

import { errorMessage, log } from "../../log";
import type { Env } from "./environment";

/**
 * What every process the host starts now is given, as the gateway's process decides it and keeps
 * it in Koyo's data folder (docs/hosts.md 5.2; `koyo_gateway_control::start::StartEnvironment`):
 * the variables to set over the login environment, which on a host put Koyo's copies of the
 * harnesses first on the `PATH` with their own folders, and the account Claude then runs as,
 * `email/organization`, which its answers about its account follow.
 */
const Given = z.object({
  vars: z.record(z.string(), z.string()),
  account: z.string().nullable(),
});
export type Given = z.infer<typeof Given>;

/** What a process is given with no gateway: nothing, and the machine's own login serves. */
export const NOTHING: Given = { vars: {}, account: null };

/**
 * What the file at `path` gives a process started now: nothing with no file, or one that doesn't
 * read, which is logged. Read at each start and never kept, so a switch reaches the next process.
 */
export function readGiven(path: string): Given {
  let text: string;
  try {
    text = readFileSync(path, "utf8");
  } catch (error) {
    if (!(error instanceof Error && "code" in error && error.code === "ENOENT")) {
      log.warn(`What a process is given at ${path} can't be read: ${errorMessage(error)}`);
    }
    return NOTHING;
  }
  try {
    return Given.parse(JSON.parse(text));
  } catch (error) {
    log.warn(`What a process is given at ${path} doesn't read: ${errorMessage(error)}`);
    return NOTHING;
  }
}

/** The login environment `login` with what `given` sets over it. */
export function givenOver(login: Env, given: Given): Env {
  return { ...login, ...given.vars };
}
