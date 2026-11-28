import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import { describe, expect, test } from "bun:test";

const SRC_ROOT = resolve(import.meta.dir, "../src");

const FORBIDDEN_PATTERNS: readonly { readonly name: string; readonly regex: RegExp }[] = [
  { name: "private Google Cloud Code endpoint", regex: /cloudcode-pa/iu },
  { name: "private v1internal endpoint", regex: /v1internal/iu },
  { name: "Antigravity OAuth Keychain item", regex: /antigravity-oauth-token/iu },
  { name: "spoofed Antigravity hub User-Agent", regex: /antigravity\/hub/iu },
  { name: "macOS Keychain password lookup", regex: /find-generic-password/iu },
  { name: "Google OAuth credentials file read", regex: /oauth_creds\.json/iu },
];

describe("Google Terms of Service compliance", () => {
  test("koyo-agent-host source never touches Google tokens or private APIs", () => {
    const files = [...new Bun.Glob("**/*.ts").scanSync({ cwd: SRC_ROOT, absolute: true })];
    expect(files.length).toBeGreaterThan(0);
    for (const file of files) {
      const source = readFileSync(file, "utf8");
      for (const pattern of FORBIDDEN_PATTERNS) {
        expect(pattern.regex.test(source), `${file} matched forbidden ${pattern.name}`).toBe(false);
      }
    }
  });
});
