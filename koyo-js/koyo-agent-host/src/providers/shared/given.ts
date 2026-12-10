import { readFileSync } from "node:fs";
import { delimiter } from "node:path";

import { z } from "zod";

import { errorMessage, log } from "../../log";
import type { Env } from "./environment";
import { stampOf } from "./files";

/**
 * What every process the host starts now is given of the pool's account in use, as the gateway's
 * process decides it and keeps it in Koyo's data folder, across its stops and starts, until the
 * device leaves the pool (docs/hosts.md 5.2;
 * `koyo_gateway_control::start::StartEnvironment`): the variables to set over the login
 * environment, the account's token where one is given, and the account Claude then runs as, its
 * email, which its answers about its account follow; none where no token is given.
 */
const Given = z.object({
  vars: z.record(z.string(), z.string()),
  account: z.string().nullable(),
});
export type Given = z.infer<typeof Given>;

/** What a warning of the account's file calls what it holds. */
const GIVEN = "What a process is given";

/** What a process is given with no file: nothing, and the machine's own login serves. */
export const NOTHING: Given = { vars: {}, account: null };

/**
 * What this device is as a host, which the gateway's process keeps in Koyo's data folder from the
 * host's join from its command line until it leaves the pool or stops following, across the
 * gateway's stops, starts and updates (`koyo_gateway_control::as_host`): the main machine it
 * follows, and what every process started on it is given of Koyo's copies of the harnesses, their
 * programs' folders first on the `PATH` and each copy's variables, its own folders among them. No
 * file on any other device.
 */
const AsHost = z.object({
  main: z.string(),
  given: z.object({
    path: z.array(z.string()),
    vars: z.record(z.string(), z.string()),
  }),
});
export type AsHost = z.infer<typeof AsHost>;

/**
 * What the file at `path` gives a process started now, read at each start: one look at the file,
 * and a read only when it's another than last time, so a switch reaches the next process. Nothing
 * with no file, or one that doesn't read, which is logged.
 */
export function readGiven(path: string): () => Given {
  let read: { readonly stamp: string | undefined; readonly given: Given } | undefined;
  return () => {
    const stamp = stampOf(path);
    if (read === undefined || read.stamp !== stamp) {
      const given = stamp === undefined ? undefined : parsed(path, Given, GIVEN);
      read = { stamp, given: given ?? NOTHING };
    }
    return read.given;
  };
}

/**
 * What the file at `path` says this device is as a host: nothing on any other device, or from a
 * file that doesn't read, which is logged.
 */
export function readAsHost(path: string): AsHost | undefined {
  return parsed(path, AsHost, "What this device is as a host");
}

/** What the file at `path` says, as `schema` reads it; nothing where it doesn't read. */
function parsed<T>(path: string, schema: z.ZodType<T>, what: string): T | undefined {
  let text: string;
  try {
    text = readFileSync(path, "utf8");
  } catch (error) {
    if (!(error instanceof Error && "code" in error && error.code === "ENOENT")) {
      log.warn(`${what} at ${path} can't be read: ${errorMessage(error)}`);
    }
    return undefined;
  }
  try {
    return schema.parse(JSON.parse(text));
  } catch (error) {
    log.warn(`${what} at ${path} doesn't read: ${errorMessage(error)}`);
    return undefined;
  }
}

/**
 * The login environment `login` with what a process started now is given over it: on a host,
 * what `host` gives of Koyo's copies, their folders first on the login `PATH` and their
 * variables; then what `given` gives of the account in use.
 */
export function givenOver(login: Env, host: AsHost | undefined, given: Given): Env {
  if (host === undefined) {
    return { ...login, ...given.vars };
  }
  const loginPath = (login["PATH"] ?? "").split(delimiter).filter((dir) => dir !== "");
  const PATH = [...host.given.path, ...loginPath].join(delimiter);
  return { ...login, PATH, ...host.given.vars, ...given.vars };
}
