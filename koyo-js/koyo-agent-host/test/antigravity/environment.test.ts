import { lstatSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { afterEach, describe, expect, test } from "bun:test";

import {
  antigravityArgs,
  antigravityAuthMethodId,
  findAntigravity,
  prepareAntigravityProfile,
} from "../../src/providers/antigravity/environment";
import { makeExecutable, removeScratch, scratch } from "../support/scratch";

afterEach(removeScratch);

describe("antigravity environment", () => {
  test("findAntigravity checks setting override, login PATH, then standard install paths", () => {
    const root = scratch();
    const home = join(root, "home");
    const custom = makeExecutable(join(root, "custom", "agy"));
    const pathBin = join(root, "path-bin", "agy");
    const standard = makeExecutable(join(home, ".antigravity", "bin", "agy"));
    expect(findAntigravity(null, { HOME: home, PATH: "" })).toBe(standard);

    makeExecutable(pathBin);
    expect(findAntigravity(null, { HOME: home, PATH: join(root, "path-bin") })).toBe(pathBin);
    expect(findAntigravity(custom, { HOME: home, PATH: join(root, "path-bin") })).toBe(custom);
  });

  test("maps auth methods and CLI args for system login vs isolated profile", () => {
    expect(antigravityAuthMethodId("oauth_personal")).toBe("oauth-personal");
    expect(antigravityAuthMethodId("oauth_business")).toBe("oauth-business");
    expect(antigravityAuthMethodId("gemini_api_key")).toBe("gemini-api-key");
    expect(antigravityAuthMethodId("agent_platform")).toBe("agent-platform");
    expect(antigravityAuthMethodId(null)).toBeNull();
    expect(antigravityArgs(null)).toEqual(["acp"]);
    expect(antigravityArgs({
      id: "work",
      dir: "/tmp/profiles/work",
      authMethod: "oauth_personal",
      gcpProject: null,
      gcpLocation: null,
    })).toEqual(["acp", "--gemini-dir", "/tmp/profiles/work", "--app-data-dir", "antigravity-acp"]);
  });

  test("prepareAntigravityProfile symlinks rules and writes non-secret settings", async () => {
    const root = scratch();
    const home = join(root, "home");
    const geminiHome = join(home, ".gemini");
    mkdirSync(join(geminiHome, "config", "skills"), { recursive: true });
    mkdirSync(join(geminiHome, "antigravity-cli", "skills"), { recursive: true });
    writeFileSync(join(geminiHome, "AGENTS.md"), "# rules\n");
    writeFileSync(join(geminiHome, "GEMINI.md"), "# gemini\n");

    const profileDir = join(root, "profiles", "work");
    const appData = join(profileDir, "antigravity-acp");
    mkdirSync(appData, { recursive: true });
    writeFileSync(join(appData, "settings.json"), JSON.stringify({ theme: "dark" }));
    writeFileSync(join(profileDir, "AGENTS.md"), "# custom override\n");

    await prepareAntigravityProfile({
      id: "work",
      dir: profileDir,
      authMethod: "agent_platform",
      gcpProject: "my-proj",
      gcpLocation: "us-central1",
    }, { HOME: home });

    expect(lstatSync(join(profileDir, "AGENTS.md")).isSymbolicLink()).toBe(false);
    expect(lstatSync(join(profileDir, "GEMINI.md")).isSymbolicLink()).toBe(true);
    expect(lstatSync(join(profileDir, "config", "skills")).isSymbolicLink()).toBe(true);
    expect(lstatSync(join(profileDir, "antigravity-cli", "skills")).isSymbolicLink()).toBe(true);

    const saved: unknown = JSON.parse(readFileSync(join(appData, "settings.json"), "utf8"));
    expect(saved).toEqual({
      theme: "dark",
      auth: { type: "agent-platform" },
      gcp: { project: "my-proj", location: "us-central1" },
    });
  });
});
