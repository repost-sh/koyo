import { describe, expect, test } from "bun:test";

import { helloLine, parseCommand } from "../src/protocol";

describe("parseCommand", () => {
  test("reads an open, at a place or not", () => {
    const line = JSON.stringify({ open: { path: "/repo/a.ts", line: 3, column: null } });
    expect(parseCommand(line)).toStrictEqual({
      ok: true,
      command: { kind: "open", path: "/repo/a.ts", line: 3, column: null },
    });
  });

  test("reads changes", () => {
    expect(parseCommand("{\"changes\":{}}"))
      .toStrictEqual({ ok: true, command: { kind: "changes" } });
  });

  const refused: [string, string][] = [
    ["a line that isn't JSON", "{\"open\":"],
    ["a key it doesn't know", JSON.stringify({ save: { id: 1 } })],
    ["two commands in one line", JSON.stringify({ changes: {}, open: { path: "/a" } })],
    ["a field a command doesn't have", JSON.stringify({ changes: { staged: true } })],
    ["a relative path", JSON.stringify({ open: { path: "a.ts", line: null, column: null } })],
    ["a line counted from 0", JSON.stringify({ open: { path: "/a", line: 0, column: null } })],
  ];
  test.each(refused)("refuses %s", (_name, line) => {
    expect(parseCommand(line).ok).toBe(false);
  });
});

test("the hello is the one line naming the folder, as Koyo reads it", () => {
  expect(helloLine("/work/app")).toBe("{\"hello\":{\"protocol\":1,\"folder\":\"/work/app\"}}\n");
});
