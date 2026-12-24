import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { afterEach, describe, expect, test } from "bun:test";

import { PICTURES } from "../src/providers/fake-pictures";
import { picturesNamed, picturesShown } from "../src/threads/answers";
import { PLACES } from "./support/places";
import { removeScratch, scratch } from "./support/scratch";

afterEach(removeScratch);

describe("the pictures an answer names", () => {
  test("are the files its images and links target, each once, not those in code or on the web",
    () => {
      const answer = [
        "![A lake](/tmp/a%20lake.png) and [the same](</tmp/a lake.png>), [another](shots/b.JPG).",
        "- [code](src/main.rs), [drawing](lake.svg), ![web](https://koyo.codes/c.png)",
        "- `![no](/tmp/d.png)`, [by URL](file:///tmp/e.webp)",
        "```\n![no](/tmp/f.png)\n```",
      ].join("\n");
      expect([...picturesNamed("/work", answer)]).toStrictEqual([
        ["/tmp/a lake.png", { sources: ["/tmp/a%20lake.png", "/tmp/a lake.png"], title: "A lake" }],
        ["/work/shots/b.JPG", { sources: ["shots/b.JPG"], title: "another" }],
        ["/tmp/e.webp", { sources: ["file:///tmp/e.webp"], title: "by URL" }],
      ]);
    });

  test("are called what it calls them first, unless that's no more than their names", () => {
    const answer = [
      "![](a.png) [a.png](a.png) [The **ledger**](a.png)",
      "[Later](a.png) ![b.png](b.png)",
    ].join("\n");
    expect([...picturesNamed("/work", answer).values()]).toStrictEqual([
      { sources: ["a.png"], title: "The ledger" },
      { sources: ["b.png"], title: undefined },
    ]);
  });

  test("are read where its agent works, those that are there and are pictures", async () => {
    const cwd = scratch();
    mkdirSync(join(cwd, "shots"));
    const bytes = Buffer.from(PICTURES[0]?.picture.data ?? "", "base64");
    writeFileSync(join(cwd, "shots/lake.jpg"), bytes);
    writeFileSync(join(cwd, "words.png"), "not a picture");
    const answer = "![Lake](shots/lake.jpg) ![Words](words.png) ![Gone](gone.png)";
    expect(await picturesShown(PLACES.of(cwd), cwd, answer)).toStrictEqual([
      { sources: ["shots/lake.jpg"], title: "Lake", name: "lake.jpg", mime: "image/png", bytes },
    ]);
  });
});
