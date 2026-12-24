import { copyFileSync, readdirSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";

import { afterEach, expect, test } from "bun:test";

import { PICTURES } from "../src/providers/fake-pictures";
import { lightCopy, Pictures } from "../src/threads/renditions";
import { removeScratch, scratch } from "./support/scratch";

afterEach(removeScratch);

/** A picture of that size, kept as a PNG. */
async function picture(width: number, height: number): Promise<string> {
  const path = join(scratch(), "picture.png");
  const small = Buffer.from(PICTURES[0]?.picture.data ?? "", "base64");
  await new Bun.Image(small).resize(width, height).png().write(path);
  return path;
}

async function sides(copy: Uint8Array): Promise<[number, number]> {
  const { width, height } = await new Bun.Image(copy).metadata();
  return [width, height];
}

test("a light copy is as big as it shows, its shape kept, and never bigger than the picture",
  async () => {
    const wide = await picture(3000, 1500);
    expect(await sides(await lightCopy(wide, "screen"))).toStrictEqual([2048, 1024]);
    expect(await sides(await lightCopy(wide, "thumbnail"))).toStrictEqual([960, 480]);
    const strip = await picture(4000, 400);
    expect(await sides(await lightCopy(strip, "thumbnail"))).toStrictEqual([960, 96]);
    const small = await picture(40, 30);
    expect(await sides(await lightCopy(small, "thumbnail"))).toStrictEqual([40, 30]);
  });

test("a file that's no picture is refused", async () => {
  const path = join(scratch(), "notes.md");
  writeFileSync(path, "# Notes");
  const refused: unknown = await lightCopy(path, "thumbnail").catch((error: unknown) => error);
  expect(refused).toMatchObject({ code: "bad_request" });
});

test("a copy is made once however many ask, and goes with its picture", async () => {
  const one = await picture(1200, 900);
  const [attachments, folder] = [dirname(one), scratch()];
  const names = [basename(one), "a.png", "b.png", "c.png", "d.png", "e.png"];
  for (const name of names.slice(1)) {
    copyFileSync(one, join(attachments, name));
  }
  const pictures = Pictures.open(attachments, folder);
  const asked = [...names, ...names].map(async (name) => await pictures.of(name, "thumbnail"));
  const made = await Promise.all(asked);
  expect(new Set(made).size).toBe(names.length);
  expect(readdirSync(folder)).toHaveLength(names.length);

  writeFileSync(join(attachments, "a.png"), "changed");
  const again = await pictures.of("a.png", "thumbnail");
  expect(await sides(await Bun.file(again).bytes())).toStrictEqual([640, 480]);

  await pictures.of("a.png", "screen").catch(() => {});
  pictures.remove(["a.png"]);
  pictures.sweep(new Set(["b.png", "c.png"]));
  expect(readdirSync(folder).toSorted()).toStrictEqual(["b.png.960.webp", "c.png.960.webp"]);
});
