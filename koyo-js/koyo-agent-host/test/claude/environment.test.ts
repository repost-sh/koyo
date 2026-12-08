import { writeFileSync } from "node:fs";
import { join } from "node:path";

import { afterEach, describe, expect, test } from "bun:test";

import { loginEnvironment, parseEnv } from "../../src/providers/shared/environment";
import { removeScratch, scratch } from "../support/scratch";

afterEach(removeScratch);

describe("the login environment", () => {
  test("is what the login shell prints, without the variables a Claude session sets", async () => {
    const home = scratch();
    writeFileSync(join(home, ".profile"), [
      "echo 'Welcome back.'",
      "export PATH=\"/login/bin:$PATH\" KEEP=yes CLAUDECODE=1",
      "export NOTE='two",
      "lines'",
    ].join("\n"));
    const env = await loginEnvironment({
      SHELL: "/bin/sh",
      HOME: home,
      PATH: "/usr/bin:/bin",
      CLAUDE_CODE_ENTRYPOINT: "sdk-ts",
    });
    expect(env["PATH"]?.startsWith("/login/bin:")).toBe(true);
    expect(env["KEEP"]).toBe("yes");
    expect(env["NOTE"]).toBe("two\nlines");
    expect(env["HOME"]).toBe(home);
    expect(env["CLAUDECODE"]).toBeUndefined();
    expect(env["CLAUDE_CODE_ENTRYPOINT"]).toBeUndefined();
  });

  test("is the host's, with the usual places on PATH, when the login shell fails", async () => {
    const env = await loginEnvironment({
      SHELL: "/usr/bin/false",
      PATH: "/custom/bin:/usr/bin",
      CLAUDECODE: "1",
      KEEP: "yes",
    });
    expect(env["PATH"]?.split(":")).toEqual([
      "/custom/bin",
      "/usr/bin",
      "/opt/homebrew/bin",
      "/usr/local/bin",
      "/bin",
      "/usr/sbin",
      "/sbin",
    ]);
    expect(env["KEEP"]).toBe("yes");
    expect(env["CLAUDECODE"]).toBeUndefined();
  });

  test("takes each variable from env -0's output, rc noise before it dropped", () => {
    expect(parseEnv("motd\nPATH=/usr/bin\0EMPTY=\0EQ=a=b\0=bad\0")).toEqual({
      PATH: "/usr/bin",
      EMPTY: "",
      EQ: "a=b",
    });
  });
});
