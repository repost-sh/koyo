import { randomUUID } from "node:crypto";
import { lstat, mkdir, readFile, rename, symlink, writeFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";

import { log } from "../../log";
import type { AntigravityAuthMethod, AntigravityProfileConfig } from "../../protocol/methods";
import { type Fields, fieldsOf } from "../shared/bounds";
import { type Env, findExecutable, homeOf } from "../shared/environment";

const APP_DATA_DIR = "antigravity-acp";
const SHARED_GEMINI_PATHS = [
  "AGENTS.md",
  "GEMINI.md",
  join("config", "skills"),
  join("antigravity-cli", "skills"),
] as const;

const AUTH_METHOD_IDS: Readonly<Record<AntigravityAuthMethod, string>> = {
  oauth_personal: "oauth-personal",
  oauth_business: "oauth-business",
  gemini_api_key: "gemini-api-key",
  agent_platform: "agent-platform",
};

/** Locates the `agy` executable via settings override, login PATH, or standard install paths. */
export function findAntigravity(setting: string | null, env: Env): string | undefined {
  const home = homeOf(env);
  return findExecutable({
    label: "Antigravity",
    binary: "agy",
    setting,
    env,
    extra: [
      join(home, ".antigravity", "bin", "agy"),
      join(home, ".local", "bin", "agy"),
      "/opt/homebrew/bin/agy",
      "/usr/local/bin/agy",
    ],
  });
}

/** Maps Koyo's `AntigravityAuthMethod` enum to `agy acp`'s wire auth method id. */
export function antigravityAuthMethodId(
  method: AntigravityAuthMethod | null | undefined,
): string | null {
  return method === null || method === undefined ? null : AUTH_METHOD_IDS[method];
}

/** CLI arguments for launching `agy acp`, using `~/.gemini` by default or an isolated profile. */
export function antigravityArgs(profile: AntigravityProfileConfig | null): string[] {
  return profile === null
    ? ["acp"]
    : ["acp", "--gemini-dir", profile.dir, "--app-data-dir", APP_DATA_DIR];
}

/**
 * Prepares an isolated `--gemini-dir` profile for manual multi-account switching.
 * Symlinks shared user rules/skills from `~/.gemini` and writes only non-secret auth/GCP
 * settings — never reading, storing, or transmitting Google OAuth credentials.
 */
export async function prepareAntigravityProfile(
  profile: AntigravityProfileConfig,
  env: Env,
): Promise<void> {
  const appData = join(profile.dir, APP_DATA_DIR);
  await mkdir(appData, { recursive: true });
  const geminiHome = join(homeOf(env), ".gemini");
  const tasks: Promise<void>[] = [writeProfileSettings(join(appData, "settings.json"), profile)];
  if (resolve(profile.dir) !== resolve(geminiHome)) {
    tasks.push(linkSharedFiles(geminiHome, profile.dir));
  }
  await Promise.all(tasks);
}

async function linkSharedFiles(geminiHome: string, profileDir: string): Promise<void> {
  await Promise.all(SHARED_GEMINI_PATHS.map(async (rel) => {
    const target = join(profileDir, rel);
    if (await pathExists(target)) {
      return;
    }
    const source = join(geminiHome, rel);
    if (await pathExists(source)) {
      await linkPath(source, target);
    }
  }));
}

async function linkPath(source: string, target: string): Promise<void> {
  try {
    await mkdir(dirname(target), { recursive: true });
    await symlink(source, target);
  } catch (error) {
    if (!isAlreadyExists(error)) {
      log.warn(`Couldn't symlink shared Antigravity path ${target}`, error);
    }
  }
}

async function writeProfileSettings(
  settingsPath: string,
  profile: AntigravityProfileConfig,
): Promise<void> {
  const authType = antigravityAuthMethodId(profile.authMethod);
  const hasGcp = profile.gcpProject !== null || profile.gcpLocation !== null;
  if (authType === null && !hasGcp) {
    return;
  }
  const raw = await readText(settingsPath);
  const existing = parseRecord(raw);
  const next: Record<string, unknown> = { ...existing };
  if (authType !== null) {
    next["auth"] = { ...fieldsOf(existing["auth"]), type: authType };
  }
  if (hasGcp) {
    next["gcp"] = {
      ...fieldsOf(existing["gcp"]),
      ...(profile.gcpProject === null ? {} : { project: profile.gcpProject }),
      ...(profile.gcpLocation === null ? {} : { location: profile.gcpLocation }),
    };
  }
  const serialized = `${JSON.stringify(next, null, 2)}\n`;
  if (raw === serialized) {
    return;
  }
  const tmp = `${settingsPath}.${randomUUID()}.tmp`;
  await writeFile(tmp, serialized, "utf8");
  await rename(tmp, settingsPath);
}

async function readText(path: string): Promise<string | null> {
  try {
    return await readFile(path, "utf8");
  } catch {
    return null;
  }
}

function parseRecord(text: string | null): Fields {
  if (text === null) {
    return {};
  }
  try {
    const parsed: unknown = JSON.parse(text);
    return fieldsOf(parsed);
  } catch {
    return {};
  }
}

async function pathExists(path: string): Promise<boolean> {
  try {
    await lstat(path);
    return true;
  } catch {
    return false;
  }
}

function isAlreadyExists(error: unknown): boolean {
  return error instanceof Error && "code" in error && error.code === "EEXIST";
}
