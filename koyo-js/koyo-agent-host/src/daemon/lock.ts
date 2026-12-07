import { closeSync, ftruncateSync, openSync, readFileSync, writeSync } from "node:fs";

import { dlopen, FFIType, type Pointer, read, type Symbols } from "bun:ffi";

/** LOCK_EX (2) and LOCK_NB (4): exclusive, and an answer at once rather than a wait. */
const LOCK_EX_NOW = 6;

/** macOS's libSystem, where `errno` is at `__error()`. */
const LIBSYSTEM = {
  flock: { args: [FFIType.i32, FFIType.i32], returns: FFIType.i32 },
  __error: { args: [], returns: FFIType.ptr },
} satisfies Symbols;

/** glibc, where `errno` is at `__errno_location()`. */
const GLIBC = {
  flock: { args: [FFIType.i32, FFIType.i32], returns: FFIType.i32 },
  __errno_location: { args: [], returns: FFIType.ptr },
} satisfies Symbols;

/** What the lock needs of the system's C library, whichever system the host runs on. */
interface Libc {
  readonly flock: (fd: number, operation: number) => number;
  /** Where the calling thread's `errno` is. */
  readonly errno: () => Pointer | bigint | null;
  /** The `errno` that says another descriptor holds the lock. */
  readonly wouldBlock: number;
}

/** Opened on first use, so nothing that never locks loads it. */
let libc: Libc | undefined;

/**
 * The C library of the system the host runs on: macOS's, whose EWOULDBLOCK is 35, or Linux's
 * glibc, whose EWOULDBLOCK is 11.
 */
function openLibc(): Libc {
  if (process.platform === "darwin") {
    const { symbols } = dlopen("/usr/lib/libSystem.B.dylib", LIBSYSTEM);
    return { flock: symbols.flock, errno: symbols.__error, wouldBlock: 35 };
  }
  if (process.platform === "linux") {
    const { symbols } = dlopen("libc.so.6", GLIBC);
    return { flock: symbols.flock, errno: symbols.__errno_location, wouldBlock: 11 };
  }
  throw new Error(`The agent host runs on macOS and Linux, not ${process.platform}.`);
}

/** The lock taken, its descriptor kept open for as long as it's held, or who holds it. */
export type Lock = { readonly kind: "held"; readonly fd: number }
  | { readonly kind: "taken"; readonly holder: string };

/** Takes the lock at `path` without waiting, writing this process's pid in it. */
export function takeLock(path: string): Lock {
  libc ??= openLibc();
  const fd = openSync(path, "a+", 0o600);
  if (libc.flock(fd, LOCK_EX_NOW) !== 0) {
    const errno = lastErrno(libc);
    closeSync(fd);
    if (errno !== libc.wouldBlock) {
      throw new Error(`Couldn't lock ${path}: errno ${String(errno)}.`);
    }
    const pid = readFileSync(path, "utf8").trim();
    return { kind: "taken", holder: pid === "" ? "an unknown pid" : `pid ${pid}` };
  }
  ftruncateSync(fd, 0);
  writeSync(fd, String(process.pid));
  return { kind: "held", fd };
}

function lastErrno(system: Libc): number {
  const errno = system.errno();
  return errno === null ? -1 : read.i32(errno);
}
