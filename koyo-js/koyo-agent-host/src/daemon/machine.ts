import { readFileSync } from "node:fs";

import { z } from "zod";

import { errorMessage, log } from "../log";
import { CliMachine } from "../protocol/cli";
import { AntigravityProfileConfig } from "../protocol/methods";
import { ProviderId } from "../protocol/model";

/**
 * What the machine runs, as its `machine.json` in the host's folder says (docs/remote.md 6.5):
 * where each agent's program is, `null` where its installer put it, the Antigravity profile in
 * use, and how each provider's own CLI starts. Only someone on the machine writes it, the Koyo
 * there or a person by hand, as a host never knows which device calls; `machine.reload` has the
 * host read it again.
 */
export const Machine = z.object({
  claudePath: z.string().min(1).nullable().default(null),
  antigravityPath: z.string().min(1).nullable().default(null),
  antigravityProfile: AntigravityProfileConfig.nullable().default(null),
  geminiPath: z.string().min(1).nullable().default(null),
  opencodePath: z.string().min(1).nullable().default(null),
  cli: z.record(ProviderId, CliMachine).default({}),
});
export type Machine = z.infer<typeof Machine>;

/** A machine whose `machine.json` says nothing: every program where its installer put it. */
export const NO_MACHINE: Machine = Machine.parse({});

/**
 * What `path` says of the machine. With no file there it says nothing; a file that can't be read
 * says nothing either, and the log says why, as the host runs on regardless.
 */
export function readMachine(path: string): Machine {
  let text: string;
  try {
    text = readFileSync(path, "utf8");
  } catch (error) {
    if (error instanceof Error && "code" in error && error.code === "ENOENT") {
      return NO_MACHINE;
    }
    log.warn(`The machine's settings at ${path} can't be read: ${errorMessage(error)}`);
    return NO_MACHINE;
  }
  try {
    return Machine.parse(JSON.parse(text));
  } catch (error) {
    log.warn(`The machine's settings at ${path} aren't what Koyo writes: ${errorMessage(error)}`);
    return NO_MACHINE;
  }
}
