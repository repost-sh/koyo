import { chmodSync, mkdirSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";

import { SOCKET_PATH_MAX, socketAddress } from "../socket";
import { type Lock, takeLock } from "./lock";

export interface Folder {
  /** The host's folder: `agents` in Koyo's data folder. */
  readonly root: string;
  /** Koyo's data folder, which the host's own `koyo` serves. */
  readonly data: string;
  /** The host's own socket, this machine's user's. */
  readonly socket: string;
  /**
   * The socket only the gateway reaches, which passes calls on from the devices of the pool and
   * the containers' doors, each naming its caller (`rpc/caller.ts`).
   */
  readonly forwarded: string;
  /**
   * The host's build, which it writes before it listens, as the daemons write theirs
   * (`koyo_daemon::claim`): what an app reads before it says a word to it.
   */
  readonly version: string;
  readonly lock: string;
  readonly log: string;
  readonly database: string;
  readonly attachments: string;
  /** The attachments on their way in, a file each until its last piece names it. */
  readonly uploads: string;
  /** What the machine runs, which only someone on it writes (`ReloadMachine`). */
  readonly machine: string;
  /**
   * The newest usage reading the chats heard of each of the pool's accounts, which the host
   * alone writes and the gateway's process records in the pool (`Readings`).
   */
  readonly readings: string;
  /** The files a provider's own CLI is started with as a chat, one folder each. */
  readonly cli: string;
  /** The socket of each container, its processes' door to the host (`Containers`). */
  readonly containers: string;
  /**
   * The terminal daemon's socket for containers (`TermDir::contained`), in its folder of Koyo's
   * data folder: the host pipes a container's chats to it, behind a line naming the container's
   * worktree.
   */
  readonly terminals: string;
  /**
   * What every process started now is given of the pool's account in use, which the gateway's
   * process keeps in Koyo's data folder across its stops and starts (docs/hosts.md 5.2;
   * `readGiven`); no file on a device that left the pool, or where none ever ran. The host
   * follows it (`followFile`), and tells its clients each time it becomes another
   * (`providersChanged`).
   */
  readonly given: string;
  /**
   * What this device is as a host, which the gateway's process keeps in Koyo's data folder from
   * its join from the command line until it stops following, across the gateway's stops and
   * starts (`readAsHost`); no file on a device that follows none. A host runs Koyo's copies of
   * the harnesses alone, in Claude's folder of Koyo's copy: a lookup of a harness stands on it,
   * and the host starts again when it changes, at a join and never at a gateway's stop or start.
   */
  readonly asHost: string;
}

export function folder(root: string): Folder {
  return {
    root,
    data: dirname(root),
    socket: join(root, "host.sock"),
    forwarded: join(root, "host.forwarded.sock"),
    version: join(root, "host.version"),
    lock: join(root, "host.lock"),
    log: join(root, "host.log"),
    database: join(root, "chats.sqlite"),
    attachments: join(root, "attachments"),
    uploads: join(root, "uploads"),
    machine: join(root, "machine.json"),
    readings: join(root, "readings.json"),
    cli: join(root, "cli"),
    containers: join(root, "containers"),
    terminals: join(dirname(root), "term", "contained.sock"),
    given: join(dirname(root), "gateway", "start-environment.json"),
    asHost: join(dirname(root), "gateway", "as-host.json"),
  };
}

/**
 * Makes the folder this user's alone and takes its lock, then clears the way for the socket: a
 * socket left there was a host's that died, since the lock is ours. Answers who holds the lock
 * when another host does.
 */
export function claim(dir: Folder): Lock {
  for (const socket of [dir.socket, dir.forwarded]) {
    if (Buffer.byteLength(socketAddress(socket)) > SOCKET_PATH_MAX) {
      const where = `${socket}, even from ${process.cwd()},`;
      throw new Error(`The socket path ${where} is too long; use a shorter KOYO_DATA_DIR.`);
    }
  }
  mkdirSync(dir.root, { recursive: true, mode: 0o700 });
  chmodSync(dir.root, 0o700);
  const lock = takeLock(dir.lock);
  if (lock.kind === "held") {
    rmSync(dir.socket, { force: true });
    rmSync(dir.forwarded, { force: true });
  }
  return lock;
}
