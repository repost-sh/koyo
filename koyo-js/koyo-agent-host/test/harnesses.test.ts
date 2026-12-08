import { chmodSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { afterEach, describe, expect, test } from "bun:test";

import { koyoHarnesses } from "../src/providers/shared/harnesses";
import { removeScratch, scratch } from "./support/scratch";

afterEach(removeScratch);

const ENV = { PATH: "/usr/bin:/bin" };

/** Puts a program that runs `body` at `path` whole, as an installer puts a new version. */
function program(path: string, body: string): string {
  writeFileSync(`${path}.new`, `#!/bin/sh\n${body}\n`);
  chmodSync(`${path}.new`, 0o755);
  renameSync(`${path}.new`, path);
  return path;
}

/**
 * A stand-in for Koyo's program in `dir`: `koyo harnesses <id> --data <data>` notes what it was
 * asked in `asked` and prints `answer`, which the test writes.
 */
function koyo(dir: string): { program: string; answer: string; asked: () => string[] } {
  const answer = join(dir, "answer.json");
  const asked = join(dir, "asked");
  writeFileSync(asked, "");
  const stand = program(join(dir, "koyo"), `echo "$*" >> '${asked}'\ncat '${answer}'`);
  return {
    program: stand,
    answer,
    asked: () => readFileSync(asked, "utf8").split("\n").filter((line) => line !== ""),
  };
}

describe("a harness's lookup", () => {
  test("asks Koyo's program, and asks again only once the executable or the machine changes",
    async () => {
      const dir = scratch();
      const stand = koyo(dir);
      const claude = program(join(dir, "claude"), "echo 2.1.0");
      const machine = join(dir, "machine.json");
      const harnesses = koyoHarnesses(stand.program, join(dir, "data"), machine);
      writeFileSync(stand.answer, found(claude, "2.1.0"));

      expect(await harnesses.find("claude", ENV)).toEqual({ executable: claude, version: "2.1.0" });
      expect(await harnesses.find("claude", ENV)).toEqual({ executable: claude, version: "2.1.0" });
      expect(stand.asked()).toEqual([`harnesses claude --data ${join(dir, "data")}`]);

      program(claude, "echo 2.1.4");
      writeFileSync(stand.answer, found(claude, "2.1.4"));
      expect(await harnesses.find("claude", ENV)).toEqual({ executable: claude, version: "2.1.4" });
      expect(await harnesses.find("claude", ENV)).toEqual({ executable: claude, version: "2.1.4" });
      expect(stand.asked()).toHaveLength(2);

      writeFileSync(machine, JSON.stringify({ claudePath: claude }));
      await harnesses.find("claude", ENV);
      expect(stand.asked()).toHaveLength(3);
    });

  test("keeps a harness found nowhere until a place it was looked for or the machine changes",
    async () => {
      const dir = scratch();
      const stand = koyo(dir);
      const machine = join(dir, "machine.json");
      const harnesses = koyoHarnesses(stand.program, join(dir, "data"), machine);
      const sought = join(dir, "gemini");
      writeFileSync(stand.answer, JSON.stringify({ found: null, sought: [sought] }));
      expect(await harnesses.find("gemini", ENV)).toBeUndefined();
      expect(await harnesses.find("gemini", ENV)).toBeUndefined();
      expect(stand.asked()).toHaveLength(1);

      program(sought, "echo 0.9.0");
      writeFileSync(stand.answer, found(sought, "0.9.0"));
      expect(await harnesses.find("gemini", ENV)).toEqual({ executable: sought, version: "0.9.0" });
      expect(stand.asked()).toHaveLength(2);
    });

  test("runs one lookup of a harness at a time, which every caller meanwhile waits on",
    async () => {
      const dir = scratch();
      const stand = koyo(dir);
      const claude = program(join(dir, "claude"), "echo 2.1.0");
      const harnesses = koyoHarnesses(stand.program, join(dir, "data"), join(dir, "machine.json"));
      writeFileSync(stand.answer, found(claude, "2.1.0"));
      const both = await Promise.all([
        harnesses.find("claude", ENV),
        harnesses.find("claude", ENV),
      ]);
      expect(both).toEqual([
        { executable: claude, version: "2.1.0" },
        { executable: claude, version: "2.1.0" },
      ]);
      expect(stand.asked()).toHaveLength(1);
    });

  test("asks again after Koyo couldn't look", async () => {
    const dir = scratch();
    const stand = koyo(dir);
    const harnesses = koyoHarnesses(stand.program, join(dir, "data"), join(dir, "machine.json"));
    program(stand.program, `echo x >> '${join(dir, "asked")}'
exit 1`);
    expect(await harnesses.find("gemini", ENV)).toBeUndefined();
    expect(await harnesses.find("gemini", ENV)).toBeUndefined();
    expect(stand.asked()).toHaveLength(2);
  });
});

/** What `koyo harnesses` prints of a harness found at `executable`, of `version`. */
function found(executable: string, version: string): string {
  return JSON.stringify({ found: { executable, version }, sought: [executable] });
}
