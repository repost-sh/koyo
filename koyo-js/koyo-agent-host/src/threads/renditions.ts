import { mkdirSync, readdirSync, renameSync, rmSync } from "node:fs";
import { join } from "node:path";

import { randomUUIDv7 } from "bun";

import { log } from "../log";
import { HostError } from "../protocol/errors";
import type { Attachment } from "../protocol/model";
import { attachmentPath, keepBytes } from "./attachments";

/** A light copy of a picture: at a phone's screen's size, or at a tile's. */
export type Light = "screen" | "thumbnail";

/** The longest side of a light copy, in pixels. */
const LONGEST: Readonly<Record<Light, number>> = { screen: 2048, thumbnail: 960 };
/** The shorter side of a tile's, which fills a square: the largest tile's on a phone's screen. */
const TILE = 480;
/** WebP's quality: what's lost of a photo or of small text on a screenshot can't be seen. */
const QUALITY = 82;
/** How many copies are made at once. */
const AT_ONCE = 4;

/**
 * The picture at `path` as a WebP no bigger than `light` shows it. WebP is what Bun encodes on
 * every system a host runs; AVIF needs a Mac's encoder.
 */
export async function lightCopy(path: string, light: Light): Promise<Uint8Array> {
  try {
    const { width, height } = await new Bun.Image(path).metadata();
    const [longer, shorter] = [Math.max(width, height), Math.min(width, height)];
    const tile = light === "thumbnail" ? TILE / shorter : 1;
    const scale = Math.min(1, tile, LONGEST[light] / longer);
    const side = (of: number): number => Math.max(1, Math.round(of * scale));
    return await new Bun.Image(path)
      .resize(side(width), side(height))
      .webp({ quality: QUALITY })
      .bytes();
  } catch (error) {
    throw new HostError("bad_request", `The file can't be read as a picture: ${String(error)}`);
  }
}

/**
 * The pictures in the attachments folder and their light copies, each made once, a few at a time,
 * and kept in a folder of their own until its picture goes. A tile's is made as its picture is
 * kept, so it's there by the time a client asks.
 */
export class Pictures {
  readonly #attachments: string;
  readonly #folder: string;
  /** The copies being made, by where each will be. */
  readonly #making = new Map<string, Promise<string>>();
  /** Those that wait for one being made to end. */
  readonly #waiting: (() => void)[] = [];
  #free = AT_ONCE;

  private constructor(attachments: string, folder: string) {
    this.#attachments = attachments;
    this.#folder = folder;
  }

  /** The pictures in `attachments`, their copies kept in `folder`, which it makes. */
  static open(attachments: string, folder: string): Pictures {
    mkdirSync(folder, { recursive: true, mode: 0o700 });
    return new Pictures(attachments, folder);
  }

  /** Where the copy of the attachment `file` as `light` is, made if it wasn't. */
  async of(file: string, light: Light): Promise<string> {
    const picture = attachmentPath(this.#attachments, file);
    const path = this.#place(file, light);
    if (await Bun.file(path).exists()) {
      return path;
    }
    const making = this.#making.get(path) ?? this.#make(picture, path, light);
    this.#making.set(path, making);
    return await making;
  }

  /** Keeps the picture of `bytes`, called `name`, as an attachment. */
  keep(name: string, mime: string, bytes: Uint8Array): Attachment {
    const kept = keepBytes(this.#attachments, name, mime, bytes);
    this.prepare(kept);
    return kept;
  }

  /** Has the tile's copy of `kept`, just put in the attachments folder, made if it's a picture. */
  prepare(kept: Attachment): void {
    if (kept.mime.startsWith("image/")) {
      this.of(kept.file, "thumbnail").catch((error: unknown) => {
        log.info(`A picture has no small copy: ${kept.file}`, error);
      });
    }
  }

  /** Removes the copies of the attachments `files`, which are gone. */
  remove(files: readonly string[]): void {
    for (const file of files) {
      rmSync(this.#place(file, "screen"), { force: true });
      rmSync(this.#place(file, "thumbnail"), { force: true });
    }
  }

  /** Removes the copies of what isn't `named`, the attachments there are. */
  sweep(named: ReadonlySet<string>): void {
    for (const copy of readdirSync(this.#folder)) {
      if (!named.has(copy.replace(/\.\d+\.webp$/u, ""))) {
        rmSync(join(this.#folder, copy), { force: true });
      }
    }
  }

  /** Where the copy of the attachment `file` as `light` is, or will be. */
  #place(file: string, light: Light): string {
    return join(this.#folder, `${file}.${String(LONGEST[light])}.webp`);
  }

  async #make(picture: string, path: string, light: Light): Promise<string> {
    if (this.#free > 0) {
      this.#free -= 1;
    } else {
      await new Promise<void>((resolve) => {
        this.#waiting.push(resolve);
      });
    }
    try {
      const partial = join(this.#folder, randomUUIDv7());
      await Bun.write(partial, await lightCopy(picture, light), { mode: 0o600 });
      renameSync(partial, path);
      return path;
    } finally {
      this.#making.delete(path);
      const next = this.#waiting.shift();
      if (next === undefined) {
        this.#free += 1;
      } else {
        next();
      }
    }
  }
}
