import type { Stats } from "node:fs";
import { readFile, stat } from "node:fs/promises";
import { join } from "node:path";

import { z } from "zod";

import { errorMessage, log } from "../../log";
import { type Env, homeOf } from "../shared/environment";

/**
 * The pool's Claude account in use, as the gateway's process keeps it in Koyo's data folder
 * (docs/hosts.md 5.2, Tokens; `koyo_accounts::pool::InUseFile`): the account, and its token for
 * hosts when it was given one.
 */
const InUse = z.object({
  email: z.string().min(1),
  organizationUuid: z.string(),
  token: z.string().min(1).nullable().default(null),
});
type InUse = z.infer<typeof InUse>;

/** A Claude login: the account it's signed in to. */
interface Login {
  readonly email: string;
  readonly organizationUuid: string;
}

/** The account a global config of Claude Code's says it's signed in to, the rest skipped. */
const GlobalConfig = z.object({
  oauthAccount: z.object({
    emailAddress: z.string(),
    organizationUuid: z.string().default(""),
  }).nullable().optional(),
});

/** The write bits of a file's mode, for the owner, its group and the rest. */
const WRITE_BITS = [0o200, 0o20, 0o2];

/**
 * What a Claude process started now signs in with (docs/hosts.md 5.2, Tokens), and so what its
 * answers about its account follow.
 */
export interface SignIn {
  /**
   * The `CLAUDE_CODE_OAUTH_TOKEN` it's given: the token of the pool's account in use, unless the
   * machine's own login is that account and serves. None with no account in use or no token for
   * it, and Claude Code then runs as whatever this machine is signed in to.
   */
  readonly token: string | null;
  /** The machine's own login, as `email/organization`; none where it's signed in to none. */
  readonly login: string | null;
}

/**
 * What a Claude process started now signs in with: the account in use as the file at `path` says
 * it, and the machine's own login, found in the login environment `env`. Read at each start and
 * never kept, so a switch reaches the next process.
 */
export async function claudeSignIn(path: string, env: Env): Promise<SignIn> {
  const [inUse, login] = await Promise.all([readInUse(path), machineLogin(env)]);
  if (inUse === undefined) {
    return { token: null, login: loginName(login) };
  }
  const serves = login?.email === inUse.email && login.organizationUuid === inUse.organizationUuid;
  return { token: serves ? null : inUse.token, login: loginName(login) };
}

/** `login` as `email/organization`. */
function loginName(login: Login | undefined): string | null {
  return login === undefined ? null : `${login.email}/${login.organizationUuid}`;
}

/**
 * What the file at `path` says; nothing with no file, or one that doesn't read, which is
 * logged.
 */
async function readInUse(path: string): Promise<InUse | undefined> {
  const text = await readText(path, "The Claude account in use");
  if (text === undefined) {
    return undefined;
  }
  try {
    return InUse.parse(JSON.parse(text));
  } catch (error) {
    log.warn(`The Claude account in use at ${path} doesn't read: ${errorMessage(error)}`);
    return undefined;
  }
}

/**
 * The machine's own Claude login: the `oauthAccount` of the global config Claude Code reads under
 * `env`, as `koyo_accounts::pool::machine_login` reads it; nothing where it's signed in to none.
 */
async function machineLogin(env: Env): Promise<Login | undefined> {
  const path = await globalConfig(env);
  const text = await readText(path, "Claude's global config");
  if (text === undefined) {
    return undefined;
  }
  try {
    const account = GlobalConfig.parse(JSON.parse(text)).oauthAccount;
    return account === undefined || account === null || account.emailAddress === ""
      ? undefined
      : { email: account.emailAddress, organizationUuid: account.organizationUuid };
  } catch (error) {
    log.warn(`Claude's global config at ${path} doesn't read: ${errorMessage(error)}`);
    return undefined;
  }
}

/**
 * The global config Claude Code reads (`koyo_accounts::paths::global_config_in`): the legacy
 * `.config.json` in its config folder when it would take that, else `.claude.json` in
 * `CLAUDE_CONFIG_DIR`, or in the home without one.
 */
async function globalConfig(env: Env): Promise<string> {
  const named = env["CLAUDE_CONFIG_DIR"];
  const dir = named === undefined || named === "" ? undefined : named;
  const home = homeOf(env);
  const legacy = join(dir ?? join(home, ".claude"), ".config.json");
  const global = join(dir ?? home, ".claude.json");
  return await takesLegacy(legacy, global) ? legacy : global;
}

/**
 * Claude Code's choice of `legacy` over `global`: a file with something in it, or one it may
 * write where `global` isn't.
 */
async function takesLegacy(legacy: string, global: string): Promise<boolean> {
  let found: Stats;
  try {
    found = await stat(legacy);
  } catch {
    return false;
  }
  if (!found.isFile()) {
    return false;
  }
  const writable = WRITE_BITS.some((bit) => Math.floor(found.mode / bit) % 2 === 1);
  return found.size > 0 || (writable && await stat(global).then(() => false, () => true));
}

/** The text of the file at `path`; nothing with no file, and a log line for any other failure. */
async function readText(path: string, what: string): Promise<string | undefined> {
  try {
    return await readFile(path, "utf8");
  } catch (error) {
    if (!(error instanceof Error && "code" in error && error.code === "ENOENT")) {
      log.warn(`${what} at ${path} can't be read: ${errorMessage(error)}`);
    }
    return undefined;
  }
}
