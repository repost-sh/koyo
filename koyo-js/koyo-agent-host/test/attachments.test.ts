import { existsSync, mkdirSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { afterEach, describe, expect, test } from "bun:test";

import { type Attachment, ATTACHMENT_PIECE_BYTES } from "../src/protocol/model";
import { Store } from "../src/store/store";
import {
  attachmentPath,
  type Ending,
  readBytes,
  sweepAttachments,
  Uploads,
} from "../src/threads/attachments";
import { Pictures } from "../src/threads/renditions";
import { Threads } from "../src/threads/threads";
import { PLACES } from "./support/places";
import { run, thread } from "./support/records";
import { removeScratch, scratch } from "./support/scratch";

afterEach(removeScratch);

/** A folder holding `files`, and the same again as whether each is still there. */
function folderOf(...files: string[]): { folder: string; left: () => boolean[] } {
  const folder = scratch();
  for (const file of files) {
    writeFileSync(join(folder, file), "");
  }
  return { folder, left: () => files.map((file) => existsSync(join(folder, file))) };
}

describe("sweeping the attachments", () => {
  test("removes every file no message names, however new, and none that one does", () => {
    const { folder, left } = folderOf("named.png", "unnamed.png");
    sweepAttachments(folder, new Set(["named.png"]));
    expect(left()).toStrictEqual([true, false]);
  });

  test("has nothing to do without a folder", () => {
    const folder = join(scratch(), "not-yet");
    expect(() => {
      sweepAttachments(folder, new Set());
    }).not.toThrow();
  });

  test("happens as a host starts, going by what the store names", () => {
    const { folder, left } = folderOf("named.png", "unnamed.png");
    const store = Store.open(":memory:");
    const chat = thread();
    const started = run(chat);
    const attachments = [{ file: "named.png", name: "named.png", mime: "image/png" }];
    const settled = { ...started, prompt: { ...started.prompt, attachments } };
    store.commit(chat.id, { thread: chat, runs: [settled] });
    const now = (): string => new Date().toISOString();

    new Threads({
      store,
      providers: [],
      attachments: folder,
      pictures: Pictures.open(folder, scratch()),
      koyo: "/Applications/Koyo.app/Contents/MacOS/koyo",
      machine: "/not/here/machine.json",
      readings: "/not/here/readings.json",
      places: PLACES,
      now,
    }).recover();

    expect(left()).toStrictEqual([true, false]);
    store.close();
  });
});

const UPLOAD = "0193a2f0-7a10-7b20-8c30-0d4e5f607182";
const ANOTHER = "0193a2f0-7a10-7b20-8c30-0d4e5f607183";
const PICTURE: Ending = { name: "failure.png", mime: "image/png" };
const PIECE = ATTACHMENT_PIECE_BYTES;

/** A host's uploads, opened as it starts, and the folders they're kept in. */
function opened(): { uploads: Uploads; folder: string; attachments: string } {
  const root = scratch();
  const folder = join(root, "uploads");
  const attachments = join(root, "attachments");
  mkdirSync(attachments);
  return { uploads: Uploads.open(folder, attachments), folder, attachments };
}

/** `size` bytes, each from where it is, so a piece out of place shows. */
function bytesOf(size: number): Buffer {
  return Buffer.from(Array.from({ length: size }, (_, at) => (at * 31) % 251));
}

/** The attachment the last piece named. */
function named(attachment: Attachment | null): Attachment {
  if (attachment === null) {
    throw new Error("The last piece named no attachment.");
  }
  return attachment;
}

describe("uploads", () => {
  test("a file of 9 MiB goes up in three pieces, named by the last, and reads back equal", () => {
    const { uploads, folder, attachments } = opened();
    const client = {};
    const file = bytesOf(9 * 1024 * 1024);
    expect(uploads.write(client, UPLOAD, file.subarray(0, PIECE), null)).toBeNull();
    expect(uploads.write(client, UPLOAD, file.subarray(PIECE, 2 * PIECE), null)).toBeNull();
    expect(readdirSync(attachments)).toStrictEqual([]);

    const attachment = named(uploads.write(client, UPLOAD, file.subarray(2 * PIECE), PICTURE));

    expect(attachment.file).toMatch(/^[0-9a-f-]{36}\.png$/u);
    expect(attachment).toMatchObject(PICTURE);
    expect(readdirSync(folder)).toStrictEqual([]);
    const path = attachmentPath(attachments, attachment.file);
    const pieces = [0, PIECE, 2 * PIECE].map((at) => readBytes(path, at));
    expect(pieces.map(({ end }) => end)).toStrictEqual([false, false, true]);
    const back = Buffer.concat(pieces.map(({ data }) => Buffer.from(data, "base64")));
    expect(back.equals(file)).toBe(true);
  });

  test("an unfinished upload goes with its client, and another client's stays", () => {
    const { uploads, folder } = opened();
    const [gone, staying] = [{}, {}];
    uploads.write(gone, UPLOAD, bytesOf(10), null);
    uploads.write(staying, ANOTHER, bytesOf(10), null);
    uploads.drop(gone);
    expect(readdirSync(folder)).toStrictEqual([ANOTHER]);
  });

  test("is added to only by the client that started it", () => {
    const { uploads } = opened();
    uploads.write({}, UPLOAD, bytesOf(10), null);
    expect(() => uploads.write({}, UPLOAD, bytesOf(10), PICTURE)).toThrow("another client's");
  });

  test("a host that starts removes what a host before left unfinished", () => {
    const { folder, attachments } = opened();
    writeFileSync(join(folder, UPLOAD), "half a picture");
    Uploads.open(folder, attachments);
    expect(readdirSync(folder)).toStrictEqual([]);
  });

  test("a file is kept by its picture's type, else its own extension, else as a file", () => {
    const { uploads } = opened();
    const kept = (end: Ending): string => named(uploads.write({}, UPLOAD, bytesOf(1), end)).file;
    expect(kept({ name: "Pasted image", mime: "image/jpeg" })).toMatch(/\.jpeg$/u);
    expect(kept({ name: "notes.md", mime: "application/octet-stream" })).toMatch(/\.md$/u);
    expect(kept({ name: "Makefile", mime: "application/octet-stream" })).toMatch(/\.file$/u);
  });
});

describe("reading an attachment back", () => {
  test("reads an empty file as one piece at its end", () => {
    const { uploads, attachments } = opened();
    const { file } = named(uploads.write({}, UPLOAD, new Uint8Array(), PICTURE));
    expect(readBytes(attachmentPath(attachments, file), 0)).toStrictEqual({ data: "", end: true });
  });

  test("reads only a plain file of the attachments folder", () => {
    const { attachments } = opened();
    expect(() => readBytes(attachmentPath(attachments, "../host.lock"), 0)).toThrow("isn't a file");
    expect(() => readBytes(attachmentPath(attachments, "gone.png"), 0)).toThrow("isn't a file");
  });
});
