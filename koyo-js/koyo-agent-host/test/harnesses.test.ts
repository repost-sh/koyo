import { chmodSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { afterEach, describe, expect, test } from "bun:test";

import { type AsHost, readGiven } from "../src/providers/shared/given";
import { type Harness, type HarnessFiles, koyoHarnesses } from "../src/providers/shared/harnesses";
import { removeScratch, scratch } from "./support/scratch";

afterEach(removeScratch);

const ENV = { PATH: "/usr/bin:/bin" };

/**
 * The files a lookup stands on in `dir`: its `machine.json`, what the device is as a host, as
 * `host` says it was at the start, and what a process is given of the account.
 */
function rule(dir: string, host?: AsHost): HarnessFiles {
  return {
    machine: join(dir, "machine.json"),
    asHost: join(dir, "as-host.json"),
    host,
    given: readGiven(join(dir, "start-environment.json")),
  };
}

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
  test("asks Koyo's program, and asks again only once the executable or the rule changes",
    async () => {
      const dir = scratch();
      const stand = koyo(dir);
      const claude = program(join(dir, "claude"), "echo 2.1.0");
      const harnesses = koyoHarnesses(stand.program, join(dir, "data"), rule(dir));
      writeFileSync(stand.answer, found(claude, "2.1.0"));
      const at = (version: string): Harness => ({
        executable: claude,
        version,
        env: ENV,
        copy: false,
      });

      expect(await harnesses.find("claude", ENV)).toEqual(at("2.1.0"));
      expect(await harnesses.find("claude", ENV)).toEqual(at("2.1.0"));
      expect(stand.asked()).toEqual([`harnesses claude --data ${join(dir, "data")}`]);

      program(claude, "echo 2.1.4");
      writeFileSync(stand.answer, found(claude, "2.1.4"));
      expect(await harnesses.find("claude", ENV)).toEqual(at("2.1.4"));
      expect(await harnesses.find("claude", ENV)).toEqual(at("2.1.4"));
      expect(stand.asked()).toHaveLength(2);

      writeFileSync(rule(dir).machine, JSON.stringify({ claudePath: claude }));
      await harnesses.find("claude", ENV);
      expect(stand.asked()).toHaveLength(3);
    });

  test("runs in the login environment with what the gateway gives over it, as it gives it now",
    async () => {
      const dir = scratch();
      const stand = koyo(dir);
      const claude = program(join(dir, "claude"), "echo 2.1.0");
      const harnesses = koyoHarnesses(stand.program, join(dir, "data"), rule(dir));
      writeFileSync(stand.answer, found(claude, "2.1.0"));
      const given = join(dir, "start-environment.json");
      writeFileSync(given, JSON.stringify({ vars: { TOKEN: "a" }, account: "a@x/o" }));
      const runs = {
        executable: claude,
        version: "2.1.0",
        env: { ...ENV, TOKEN: "a" },
        copy: false,
      };
      expect(await harnesses.find("claude", ENV)).toEqual(runs);

      writeFileSync(given, JSON.stringify({ vars: { TOKEN: "b" }, account: "b@x/o" }));
      const switched = { ...runs, env: { ...ENV, TOKEN: "b" } };
      expect(await harnesses.find("claude", ENV)).toEqual(switched);
      expect(stand.asked()).toHaveLength(1);
    });

  test("runs Koyo's copy on a host in its own folders, the gateway down too", async () => {
    const dir = scratch();
    const stand = koyo(dir);
    const copy = program(join(dir, "claude"), "echo 2.1.0");
    const vars = { CLAUDE_CONFIG_DIR: "/copies/.claude" };
    const host = { main: "a".repeat(64), given: { path: ["/copies/bin"], vars } };
    const harnesses = koyoHarnesses(stand.program, join(dir, "data"), rule(dir, host));
    writeFileSync(stand.answer, found(copy, "2.1.0"));
    const given = join(dir, "start-environment.json");
    writeFileSync(given, JSON.stringify({ vars: { TOKEN: "a" }, account: "a@x/o" }));
    const copies = { PATH: "/copies/bin:/usr/bin:/bin", ...vars };
    const runs = { executable: copy, version: "2.1.0", env: { ...copies, TOKEN: "a" }, copy: true };
    expect(await harnesses.find("claude", ENV)).toEqual(runs);

    rmSync(given);
    const down = { executable: copy, version: "2.1.0", env: copies, copy: true };
    expect(await harnesses.find("claude", ENV)).toEqual(down);
  });

  test("asks again once the machine follows a main machine, and then finds Koyo's copy alone",
    async () => {
      const dir = scratch();
      const stand = koyo(dir);
      const persons = program(join(dir, "claude"), "echo 2.1.0");
      const harnesses = koyoHarnesses(stand.program, join(dir, "data"), rule(dir));
      writeFileSync(stand.answer, found(persons, "2.1.0"));
      const theirs = { executable: persons, version: "2.1.0", env: ENV, copy: false };
      expect(await harnesses.find("claude", ENV)).toEqual(theirs);

      const copy = join(dir, "data", "harnesses", ".local", "bin", "claude");
      writeFileSync(stand.answer, JSON.stringify({ found: null, sought: [copy] }));
      const host = { main: "a".repeat(64), given: { path: [], vars: {} } };
      writeFileSync(rule(dir).asHost, JSON.stringify(host));
      expect(await harnesses.find("claude", ENV)).toBeUndefined();
      expect(stand.asked()).toHaveLength(2);
    });

  test("keeps a harness found nowhere until a place it was looked for or the rule changes",
    async () => {
      const dir = scratch();
      const stand = koyo(dir);
      const harnesses = koyoHarnesses(stand.program, join(dir, "data"), rule(dir));
      const sought = join(dir, "gemini");
      writeFileSync(stand.answer, JSON.stringify({ found: null, sought: [sought] }));
      expect(await harnesses.find("gemini", ENV)).toBeUndefined();
      expect(await harnesses.find("gemini", ENV)).toBeUndefined();
      expect(stand.asked()).toHaveLength(1);

      program(sought, "echo 0.9.0");
      writeFileSync(stand.answer, found(sought, "0.9.0"));
      const gemini = { executable: sought, version: "0.9.0", env: ENV, copy: false };
      expect(await harnesses.find("gemini", ENV)).toEqual(gemini);
      expect(stand.asked()).toHaveLength(2);
    });

  test("runs one lookup of a harness at a time, which every caller meanwhile waits on",
    async () => {
      const dir = scratch();
      const stand = koyo(dir);
      const claude = program(join(dir, "claude"), "echo 2.1.0");
      const harnesses = koyoHarnesses(stand.program, join(dir, "data"), rule(dir));
      writeFileSync(stand.answer, found(claude, "2.1.0"));
      const both = await Promise.all([
        harnesses.find("claude", ENV),
        harnesses.find("claude", ENV),
      ]);
      expect(both).toEqual([
        { executable: claude, version: "2.1.0", env: ENV, copy: false },
        { executable: claude, version: "2.1.0", env: ENV, copy: false },
      ]);
      expect(stand.asked()).toHaveLength(1);
    });

  test("asks again after Koyo couldn't look", async () => {
    const dir = scratch();
    const stand = koyo(dir);
    const harnesses = koyoHarnesses(stand.program, join(dir, "data"), rule(dir));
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
