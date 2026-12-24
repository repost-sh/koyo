import { expect, test } from "bun:test";

import { AcpStream } from "../../src/providers/acp/stream";
import { Sink } from "../support/provider";

const image = (data: string): {
  type: "content";
  content: { type: "image"; mimeType: string; data: string };
} => ({ type: "content", content: { type: "image", mimeType: "image/png", data } });

test("a call's pictures are reported once, as it ends, as its last content had them", () => {
  const sink = new Sink();
  const stream = new AcpStream(sink, {
    onOptions: () => {},
    onCommands: () => {},
    onMode: () => {},
    onMeta: () => {},
  });
  stream.beginTurn();
  const call = { toolCallId: "t1", title: "Screenshot" };
  stream.handle({ sessionUpdate: "tool_call", ...call, status: "in_progress" });
  const update = { sessionUpdate: "tool_call_update" as const, ...call };
  stream.handle({ ...update, status: "in_progress", content: [image("Zmlyc3Q=")] });
  stream.handle({ ...update, status: "in_progress", content: [image("bGFzdA==")] });
  stream.handle({ ...update, status: "completed" });
  stream.handle({ ...update, status: "completed", content: [image("bGFzdA==")] });

  expect(sink.of("item.updated").map((event) => event.pictures)).toStrictEqual([
    [],
    [],
    [{ mime: "image/png", data: "bGFzdA==" }],
    [],
  ]);
});
