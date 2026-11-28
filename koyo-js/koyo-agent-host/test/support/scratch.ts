import { chmodSync, mkdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

/** This file is at koyo-js/koyo-agent-host/test/support/ in the checkout. */
const ROOT = join(import.meta.dir, "../../../../.superpowers/t");

let count = 0;
const made: string[] = [];

/** A new, empty folder of this test process's own, until the test ends. */
export function scratch(): string {
  count += 1;
  const dir = join(ROOT, `ah${String(process.pid)}-${String(count)}`);
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  made.push(dir);
  return dir;
}

/** Removes every folder `scratch` made. */
export function removeScratch(): void {
  for (const dir of made.splice(0)) {
    rmSync(dir, { recursive: true, force: true });
  }
}

/** The permission bits of `path`, in octal. */
export function permissions(path: string): string {
  return (statSync(path).mode % 0o1000).toString(8);
}

/** Writes a stub `0o755` executable file at `path` (creating parents) and returns `path`. */
export function makeExecutable(path: string): string {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, "#!/bin/sh\nexit 0\n");
  chmodSync(path, 0o755);
  return path;
}
