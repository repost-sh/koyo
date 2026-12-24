import {
  appendFileSync,
  closeSync,
  existsSync,
  fstatSync,
  lstatSync,
  mkdirSync,
  openSync,
  readdirSync,
  readSync,
  renameSync,
  rmSync,
  writeFileSync,
  writeSync,
} from "node:fs";
import { basename, dirname, join } from "node:path";

import { randomUUIDv7 } from "bun";

import { HostError } from "../protocol/errors";
import { type Attachment, ATTACHMENT_PIECE_BYTES } from "../protocol/model";

/**
 * Refuses a message with neither words nor files, and an attachment that isn't a plain file of
 * `folder`'s own (no `..`, no links out).
 */
export function checkMessage(
  folder: string,
  text: string,
  attachments: readonly Attachment[],
): void {
  if (text.trim() === "" && attachments.length === 0) {
    throw new HostError("bad_request", "A message needs words or a file.");
  }
  for (const { file } of attachments) {
    checkFile(folder, file);
  }
}

/** Refuses `file` unless it's a plain file of `folder`'s own (no `..`, no links out). */
function checkFile(folder: string, file: string): void {
  if (!isPlainName(file) || !isFile(join(folder, file))) {
    throw new HostError("bad_request", `\`${file}\` isn't a file in the attachments folder.`);
  }
}

/** What an upload's last piece says of its file. */
export interface Ending {
  readonly name: string;
  readonly mime: string;
}

/**
 * The attachments on their way in (docs/remote.md 6.4): each upload's pieces so far in a file
 * of `folder` named by its id, which only the client that started it writes to. Its last piece
 * moves it into the attachments folder under a name of the host's, which a message may then
 * attach. A client that goes takes its unfinished uploads with it, and a host that starts has
 * no client yet, so it clears every one.
 */
export class Uploads {
  readonly #folder: string;
  readonly #attachments: string;
  /** The client of each unfinished upload, by its id. */
  readonly #clients = new Map<string, object>();

  private constructor(folder: string, attachments: string) {
    this.#folder = folder;
    this.#attachments = attachments;
  }

  /**
   * The uploads of a host that starts, kept in `folder` until they're named in `attachments`:
   * none, as no client is connected yet to finish one, so what a host before left is removed.
   */
  static open(folder: string, attachments: string): Uploads {
    rmSync(folder, { recursive: true, force: true });
    mkdirSync(folder, { recursive: true, mode: 0o700 });
    return new Uploads(folder, attachments);
  }

  /**
   * Adds `data` to upload `id` of `client`, starting it if it's new. With `end` that was its last
   * piece: the file is named in the attachments folder, and its attachment answered.
   */
  write(client: object, id: string, data: Uint8Array, end: Ending | null): Attachment | null {
    const owner = this.#clients.get(id);
    if (owner !== undefined && owner !== client) {
      throw new HostError("conflict", `Upload ${id} is another client's.`);
    }
    this.#clients.set(id, client);
    const partial = join(this.#folder, id);
    appendFileSync(partial, data, { mode: 0o600 });
    if (end === null) {
      return null;
    }
    const file = `${randomUUIDv7()}.${extension(end)}`;
    renameSync(partial, join(this.#attachments, file));
    this.#clients.delete(id);
    return { file, name: end.name, mime: end.mime, keptAt: now() };
  }

  /** Removes the unfinished uploads of `client`, which has gone. */
  drop(client: object): void {
    for (const [id, owner] of this.#clients) {
      if (owner === client) {
        this.#clients.delete(id);
        rmSync(join(this.#folder, id), { force: true });
      }
    }
  }
}

/**
 * What a file is kept as, after its name: a picture by its type, as the model takes it by its
 * type too; any other file by its own extension; `file` with neither.
 */
function extension({ name, mime }: Ending): string {
  const picture = /^image\/([a-z0-9]{1,16})$/u.exec(mime)?.[1];
  const named = /\.([A-Za-z0-9]{1,16})$/u.exec(name)?.[1];
  return picture ?? named ?? "file";
}

/** Now, as the host writes a time. */
function now(): string {
  return new Date().toISOString();
}

/** Keeps the file of `bytes`, called `name`, in `folder` under a name of the host's. */
export function keepBytes(
  folder: string,
  name: string,
  mime: string,
  bytes: Uint8Array,
): Attachment {
  const file = `${randomUUIDv7()}.${extension({ name, mime })}`;
  writeFileSync(join(folder, file), bytes, { mode: 0o600, flag: "wx" });
  return { file, name, mime, keptAt: now() };
}

/** A piece of an attachment read back, base64, and whether it reaches the file's end. */
export interface ReadPiece {
  readonly data: string;
  readonly end: boolean;
}

/** Where the attachment `file` of `folder` is. */
export function attachmentPath(folder: string, file: string): string {
  checkFile(folder, file);
  return join(folder, file);
}

/** Up to `ATTACHMENT_PIECE_BYTES` of the file at `path`, from `offset`. */
export function readBytes(path: string, offset: number): ReadPiece {
  const fd = openSync(path, "r");
  try {
    const size = fstatSync(fd).size;
    const piece = Buffer.alloc(Math.max(0, Math.min(ATTACHMENT_PIECE_BYTES, size - offset)));
    const read = readSync(fd, piece, 0, piece.length, offset);
    return { data: piece.subarray(0, read).toString("base64"), end: offset + read >= size };
  } finally {
    closeSync(fd);
  }
}

/**
 * Writes a piece of the file at `path` at `offset`, base64 `data`: the first piece, at 0, makes
 * the file, its folders too, and refuses one that's there.
 */
export function writeBytes(path: string, offset: number, data: string): void {
  if (offset === 0) {
    mkdirSync(dirname(path), { recursive: true, mode: 0o700 });
  }
  const bytes = Buffer.from(data, "base64");
  const fd = openSync(path, offset === 0 ? "wx" : "r+", 0o600);
  try {
    writeSync(fd, bytes, 0, bytes.length, offset);
  } finally {
    closeSync(fd);
  }
}

/** Removes the files a deleted chat attached. */
export function removeAttachments(folder: string, files: readonly string[]): void {
  for (const file of files.filter(isPlainName)) {
    rmSync(join(folder, file), { force: true });
  }
}

/**
 * Removes the files of `folder` that no message, tool or answer names. A file comes into the
 * folder as the message that attaches it is sent, or as the tool that gave it back or the answer
 * that shows it ends, so one nothing names is one whose message or row never came: what a client
 * was sending as the host before stopped, or a deleted chat's left behind. Only a host that serves
 * no client yet may sweep, for that.
 */
export function sweepAttachments(folder: string, named: ReadonlySet<string>): void {
  if (!existsSync(folder)) {
    return;
  }
  const unnamed = readdirSync(folder).filter((file) => !named.has(file));
  for (const path of unnamed.map((file) => join(folder, file))) {
    if (lstatSync(path).isFile()) {
      rmSync(path, { force: true });
    }
  }
}

export function isPlainName(file: string): boolean {
  return file !== "." && file !== ".." && basename(file) === file;
}

function isFile(path: string): boolean {
  try {
    return lstatSync(path).isFile();
  } catch {
    return false;
  }
}
