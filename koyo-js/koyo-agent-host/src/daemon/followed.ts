import { mkdirSync, watch } from "node:fs";
import { basename, dirname } from "node:path";

import { errorMessage, log } from "../log";
import { stampOf } from "../providers/shared/files";

/**
 * Follows the file at `path`, which another of Koyo's processes keeps in its own folder:
 * `changed` is called each time it becomes another (`stampOf`), made, replaced, written or
 * removed. The system tells of it, by a watch on its folder, where a write through a new file
 * and a rename lands; the folder is made if it isn't there, as whoever reaches a daemon first
 * makes its folder, so the one watch is set as the following starts and holds from then on. The
 * file is looked at as the system tells, and never by the clock. Gives what ends the following.
 * A folder that can't be watched is logged, and nothing is told of its file.
 *
 * What Bun's watch leaves out, measured on Bun 1.4.4, and where that falls:
 * - On macOS, a change in a watch's first moments: of 40 changes each, 16 untold in the turn the
 *   watch was set, 1 at 5 ms, none from 10 ms. The host sets the watch before it listens, when
 *   no client has asked it anything, and whoever asks later is answered from the file as it is.
 * - On Linux, word of a file that reads as the word before it, of the same file in the same
 *   way, in the same millisecond. A file kept through a new file and a rename is always told
 *   of, as word of its new file comes between; a file removed in the millisecond it was last
 *   kept and looked at is not, which no process of Koyo's does: the gateway removes its files
 *   only as the device leaves the pool.
 */
export function followFile(path: string, changed: () => void): () => void {
  const folder = dirname(path);
  const name = basename(path);
  let stamp = stampOf(path);
  const look = (): void => {
    const now = stampOf(path);
    if (now !== stamp) {
      stamp = now;
      changed();
    }
  };
  try {
    mkdirSync(folder, { recursive: true });
    const watcher = watch(folder, (_event, told) => {
      if (told === null || told === name) {
        look();
      }
    });
    watcher.on("error", (error) => {
      log.warn(`The watch on ${folder} failed: ${errorMessage(error)}`);
    });
    look();
    return () => {
      watcher.close();
    };
  } catch (error) {
    log.warn(`${path} can't be followed: ${errorMessage(error)}`);
    return () => {};
  }
}
