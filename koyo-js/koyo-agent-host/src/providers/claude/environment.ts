import { join } from "node:path";

import { binaryCandidates, type Env, findExecutable, homeOf } from "../shared/environment";

function extraPaths(env: Env): readonly string[] {
  const home = homeOf(env);
  return [
    join(home, ".local/bin/claude"),
    join(home, ".claude/local/claude"),
    "/opt/homebrew/bin/claude",
    "/usr/local/bin/claude",
  ];
}

/**
 * Where `claude` may be, in the order it's looked for: Koyo's setting, the login PATH, then
 * where its installers put it.
 */
export function candidates(setting: string | null, env: Env): string[] {
  return binaryCandidates("claude", setting, env, extraPaths(env));
}

/** The first place `claude` is, as a file the person may run; `undefined` when it's nowhere. */
export function findClaude(setting: string | null, env: Env): string | undefined {
  return findExecutable({
    label: "Claude",
    binary: "claude",
    setting,
    env,
    extra: extraPaths(env),
  });
}
