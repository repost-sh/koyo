import { randomUUID } from "node:crypto";
import { rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { describe, expect, test } from "bun:test";

import type { TurnInput } from "../../src/providers/provider";
import { Sink, turnOf } from "../support/provider";
import { settle, until } from "../support/wait";
import { AGY_SESSION, agyPeer, agySession, type MockAcpPeer, sent } from "./support";

const PROMPT = "session/prompt";

/** A message with the picture at `path`. */
function withImage(text: string, path: string): TurnInput {
  return { ...turnOf(text), attachments: [{ path, mime: "image/png" }] };
}

/** A message whose picture isn't there to read. */
function unreadable(): TurnInput {
  return withImage("Look at this", join(tmpdir(), randomUUID(), "shot.png"));
}

function say(server: MockAcpPeer, text: string): void {
  const content = { type: "text", text };
  server.update(AGY_SESSION, { sessionUpdate: "agent_message_chunk", content });
}

/** The event types from the turn's `turn.finished` on: only it, when the turn ended last. */
function fromFinish(sink: Sink): string[] {
  const types = sink.types();
  return types.slice(types.indexOf("turn.finished"));
}

describe("Steering an ACP turn", () => {
  test("carries the turn on to the steered message's answer, in the order agy answers",
    async () => {
      let steerAnswered = false;
      const peer = agyPeer((packet, server) => {
        if (packet.method !== "session/prompt") {
          return;
        }
        const [original] = sent(server, PROMPT);
        if (packet.id === original?.id) {
          say(server, "1. One comes first.");
          return;
        }
        server.reply(original?.id, { stopReason: "end_turn" });
        setTimeout(() => {
          say(server, " 2. Two follows.");
          server.update(AGY_SESSION, { sessionUpdate: "usage_update", used: 5200, size: 200_000 });
          say(server, "\n\nBANANA");
          server.reply(packet.id, {
            stopReason: "end_turn",
            usage: { inputTokens: 4100, outputTokens: 900 },
          });
          steerAnswered = true;
        }, 0);
      });
      const sink = new Sink();
      const session = agySession(peer, sink);

      session.start(turnOf("Count to sixty"));
      expect(await until(() => sink.of("item.appended").length === 1, 1_000)).toBe(true);
      expect(session.steer(turnOf("Stop counting and say BANANA"))).toBe(true);
      expect(await until(() => steerAnswered, 1_000)).toBe(true);
      await settle();

      expect(sent(peer, PROMPT).map((packet) => packet.params?.["prompt"])).toEqual([
        [{ type: "text", text: "Count to sixty" }],
        [{ type: "text", text: "Stop counting and say BANANA" }],
      ]);
      expect(fromFinish(sink)).toEqual(["turn.finished"]);
      expect(sink.of("item.appended").map((event) => event.text)).toEqual([
        "1. One comes first.",
        " 2. Two follows.",
        "\n\nBANANA",
      ]);
      expect(sink.of("turn.finished")[0]).toMatchObject({
        outcome: "completed",
        failure: null,
        usage: {
          inputTokens: 4100,
          outputTokens: 900,
          contextTokens: 5200,
          contextWindow: 200_000,
        },
      });
      await session.close();
    });

  test("Stop pressed while the steered message runs cancels agy's turn", async () => {
    const peer = agyPeer((packet, server) => {
      const [original, steered] = sent(server, PROMPT);
      if (packet.method === "session/cancel") {
        server.reply(steered?.id, { stopReason: "cancelled" });
        return;
      }
      if (packet.method === "session/prompt" && packet.id === steered?.id) {
        server.reply(original?.id, { stopReason: "end_turn" });
        say(server, "BANANA");
      }
    });
    const sink = new Sink();
    const session = agySession(peer, sink);

    session.start(turnOf("Count to sixty"));
    expect(await until(() => sent(peer, PROMPT).length === 1, 1_000)).toBe(true);
    expect(session.steer(turnOf("Stop counting and say BANANA"))).toBe(true);
    expect(await until(() => sink.of("item.appended").length === 1, 1_000)).toBe(true);
    await session.interrupt();
    await sink.finished;
    await settle();

    expect(sent(peer, "session/cancel")).toHaveLength(1);
    expect(sink.of("turn.finished")).toHaveLength(1);
    expect(sink.of("turn.finished")[0]).toMatchObject({ outcome: "interrupted", failure: null });
    await session.close();
  });

  test("a steered message whose image can't be read never reaches agy, and the turn completes",
    async () => {
      const peer = agyPeer((packet, server) => {
        if (packet.method === "session/prompt") {
          say(server, "Counting.");
        }
      });
      const sink = new Sink();
      const session = agySession(peer, sink);
      session.start(turnOf("Count to sixty"));
      expect(await until(() => sink.of("item.appended").length === 1, 1_000)).toBe(true);
      expect(session.steer(unreadable())).toBe(true);
      peer.reply(sent(peer, PROMPT)[0]?.id, {
        stopReason: "end_turn",
        usage: { inputTokens: 300, outputTokens: 40 },
      });
      await sink.finished;
      await settle();

      expect(sent(peer, PROMPT)).toHaveLength(1);
      expect(fromFinish(sink)).toEqual(["turn.finished"]);
      expect(sink.of("turn.finished")[0]).toMatchObject({
        outcome: "completed",
        failure: null,
        usage: { inputTokens: 300, outputTokens: 40 },
      });
      await session.close();
    });

  test("a message steered into a turn that's stopping is turned down without reading it",
    async () => {
      const peer = agyPeer((packet, server) => {
        if (packet.method === "session/cancel") {
          server.reply(sent(server, PROMPT)[0]?.id, { stopReason: "cancelled" });
        }
      });
      const sink = new Sink();
      const session = agySession(peer, sink);
      session.start(turnOf("Count to sixty"));
      expect(await until(() => sent(peer, PROMPT).length === 1, 1_000)).toBe(true);
      await session.interrupt();
      expect(session.steer(unreadable())).toBe(false);
      await sink.finished;
      await settle();

      expect(sent(peer, PROMPT)).toHaveLength(1);
      expect(sink.of("turn.finished")).toHaveLength(1);
      expect(sink.of("turn.finished")[0]).toMatchObject({ outcome: "interrupted", failure: null });
      await session.close();
    });

  test("a steered message agy fails after it answered the first fails the turn", async () => {
    let steerAnswered = false;
    const peer = agyPeer((packet, server) => {
      const [original, steered] = sent(server, PROMPT);
      if (packet.method !== "session/prompt" || packet.id !== steered?.id) {
        return;
      }
      server.reply(original?.id, { stopReason: "end_turn" });
      setTimeout(() => {
        say(server, "BANANA");
        server.replyError(packet.id, -32603, "The model is overloaded.");
        steerAnswered = true;
      }, 0);
    });
    const sink = new Sink();
    const session = agySession(peer, sink);

    session.start(turnOf("Count to sixty"));
    expect(await until(() => sent(peer, PROMPT).length === 1, 1_000)).toBe(true);
    expect(session.steer(turnOf("Stop counting and say BANANA"))).toBe(true);
    expect(await until(() => steerAnswered, 1_000)).toBe(true);
    await settle();

    expect(fromFinish(sink)).toEqual(["turn.finished"]);
    expect(sink.of("turn.finished")[0]).toMatchObject({
      outcome: "failed",
      failure: { kind: "overloaded" },
    });
    await session.close();
  });

  test("a steered message agy fails while the first runs leaves the turn to complete on it",
    async () => {
      const peer = agyPeer((packet, server) => {
        const [original, steered] = sent(server, PROMPT);
        if (packet.method !== "session/prompt" || packet.id !== steered?.id) {
          return;
        }
        server.replyError(packet.id, -32603, "The model is overloaded.");
        setTimeout(() => {
          say(server, "60. Done.");
          server.reply(original?.id, {
            stopReason: "end_turn",
            usage: { inputTokens: 700, outputTokens: 80 },
          });
        }, 0);
      });
      const sink = new Sink();
      const session = agySession(peer, sink);

      session.start(turnOf("Count to sixty"));
      expect(await until(() => sent(peer, PROMPT).length === 1, 1_000)).toBe(true);
      expect(session.steer(turnOf("Stop counting and say BANANA"))).toBe(true);
      await sink.finished;
      await settle();

      expect(fromFinish(sink)).toEqual(["turn.finished"]);
      expect(sink.of("item.appended").map((event) => event.text)).toEqual(["60. Done."]);
      expect(sink.of("turn.finished")[0]).toMatchObject({
        outcome: "completed",
        failure: null,
        usage: { inputTokens: 700, outputTokens: 80 },
      });
      await session.close();
    });

  test("steered messages reach agy in the order they were sent, however long each takes to read",
    async () => {
      const peer = agyPeer(() => {});
      const sink = new Sink();
      const session = agySession(peer, sink);
      const shot = join(tmpdir(), `${randomUUID()}.png`);
      await Bun.write(shot, "a picture");

      session.start(turnOf("Count to sixty"));
      expect(await until(() => sent(peer, PROMPT).length === 1, 1_000)).toBe(true);
      expect(session.steer(withImage("Look at this", shot))).toBe(true);
      expect(session.steer(turnOf("Then say BANANA"))).toBe(true);
      expect(await until(() => sent(peer, PROMPT).length === 3, 1_000)).toBe(true);
      for (const packet of sent(peer, PROMPT)) {
        peer.reply(packet.id, { stopReason: "end_turn" });
      }
      await sink.finished;

      expect(sent(peer, PROMPT).map((packet) => packet.params?.["prompt"])).toEqual([
        [{ type: "text", text: "Count to sixty" }],
        [
          { type: "image", mimeType: "image/png", data: btoa("a picture") },
          { type: "text", text: "Look at this" },
        ],
        [{ type: "text", text: "Then say BANANA" }],
      ]);
      expect(sink.of("turn.finished")).toHaveLength(1);
      await session.close();
      await rm(shot);
    });
});
