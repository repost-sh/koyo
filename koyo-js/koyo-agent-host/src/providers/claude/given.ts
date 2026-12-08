import { readFile } from "node:fs/promises";

import { z } from "zod";

import { errorMessage, log } from "../../log";

/**
 * What a Claude process started now is given of the pool's account in use, as the gateway's
 * process decides it and keeps it in Koyo's data folder (docs/hosts.md 5.2, Tokens;
 * `koyo_gateway_control::start::StartEnvironment`): the variables to set over the login
 * environment, and the account it then runs as, `email/organization`, which its answers about
 * its account follow.
 */
const Given = z.object({
  vars: z.record(z.string(), z.string()),
  account: z.string().nullable(),
});
export type Given = z.infer<typeof Given>;

/** What a process is given with no gateway: nothing, and the machine's own login serves. */
export const NOTHING: Given = { vars: {}, account: null };

/**
 * What the file at `path` gives a Claude process started now: nothing with no file, or one that
 * doesn't read, which is logged. Read at each start and never kept, so a switch reaches the next
 * process.
 */
export async function readGiven(path: string): Promise<Given> {
  let text: string;
  try {
    text = await readFile(path, "utf8");
  } catch (error) {
    if (!(error instanceof Error && "code" in error && error.code === "ENOENT")) {
      log.warn(`What Claude is given at ${path} can't be read: ${errorMessage(error)}`);
    }
    return NOTHING;
  }
  try {
    return Given.parse(JSON.parse(text));
  } catch (error) {
    log.warn(`What Claude is given at ${path} doesn't read: ${errorMessage(error)}`);
    return NOTHING;
  }
}
