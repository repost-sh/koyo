import { basename, resolve } from "node:path";

import { log } from "../log";
import { pieces } from "../place/pieces";
import type { Place } from "../place/place";
import { imageMime } from "../providers/shared/prompts";

/** The most bytes a picture an answer shows may have to be kept. */
const MOST_BYTES = 32 * 1024 * 1024;
/** What a file a chat shows as a picture is called. */
const PICTURE_FILE = /\.(?:png|jpe?g|gif|webp)$/iu;

/**
 * A picture an answer shows: what it's written as there, each way once, and its file's name, type
 * and bytes.
 */
export interface Shown {
  readonly sources: readonly string[];
  /** What the answer calls it, where that's more than its name. */
  readonly title: string | undefined;
  readonly name: string;
  readonly mime: string;
  readonly bytes: Uint8Array;
}

/** The file `source`, a link's target in an answer, names in `cwd`, if that's a picture's. */
function pictureFile(cwd: string, source: string): string | undefined {
  const target = source.startsWith("file://") ? source.slice("file://".length) : source;
  if (target.includes("://") || !PICTURE_FILE.test(target)) {
    return undefined;
  }
  try {
    return resolve(cwd, decodeURIComponent(target));
  } catch {
    return resolve(cwd, target);
  }
}

/** How an answer writes a picture: its targets, and what it calls it. */
export type Written = Pick<Shown, "sources" | "title">;

/**
 * The picture files `text`, an answer's markdown, shows as images or links to, each once in its
 * order: with each way it's written, and called what it's first called.
 */
export function picturesNamed(cwd: string, text: string): Map<string, Written> {
  const named = new Map<string, Written>();
  const add = (words: string, source: string): string => {
    const path = pictureFile(cwd, source);
    if (path !== undefined) {
      const known = named.get(path);
      named.set(path, {
        sources: [...new Set(known?.sources).add(source)],
        title: known?.title ?? titled(words, path, source),
      });
    }
    return "";
  };
  Bun.markdown.render(text, {
    image: (words, { src }) => add(words, src),
    link: (words, { href }) => add(words, href),
  });
  return named;
}

/** What `words` call the picture at `path`, written as `source`; none for no more than its name. */
function titled(words: string, path: string, source: string): string | undefined {
  const title = words.trim();
  return ["", basename(path), path, source].includes(title) ? undefined : title;
}

/** The picture at `path` in `place`; none when there's no such file, or it's no picture. */
async function pictureAt(
  place: Place,
  path: string,
): Promise<Pick<Shown, "mime" | "bytes"> | undefined> {
  const read: Buffer[] = [];
  let size = 0;
  try {
    for await (const { data } of pieces(place, path)) {
      const piece = Buffer.from(data, "base64");
      read.push(piece);
      size += piece.length;
      if (size > MOST_BYTES) {
        log.info(`A picture an answer shows is too big to keep: ${path}`);
        return undefined;
      }
    }
    const bytes = Buffer.concat(read, size);
    const { format } = await new Bun.Image(bytes).metadata();
    const mime = imageMime(`image/${format}`);
    return mime === undefined ? undefined : { mime, bytes };
  } catch (error) {
    log.info(`A picture an answer names couldn't be read: ${path}`, error);
    return undefined;
  }
}

/** The pictures `text`, the answer of an agent that works in `cwd` of `place`, shows. */
export async function picturesShown(place: Place, cwd: string, text: string): Promise<Shown[]> {
  const shown: Shown[] = [];
  for (const [path, written] of picturesNamed(cwd, text)) {
    const picture = await pictureAt(place, path);
    if (picture !== undefined) {
      shown.push({ ...written, name: basename(path), ...picture });
    }
  }
  return shown;
}
