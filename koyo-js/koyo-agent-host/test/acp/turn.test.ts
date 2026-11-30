import { describe, expect, test } from "bun:test";

import { AcpRpc } from "../../src/providers/acp/rpc";
import type { ContentBlock } from "../../src/providers/acp/schema";
import { AcpTurn, type TurnEnding } from "../../src/providers/acp/turn";
import { until } from "../support/wait";
import { AGY_SESSION, MockAcpPeer, sent } from "./support";

describe("AcpTurn", () => {
  test("a message steered into a turn that's stopping is never read", async () => {
    const peer = new MockAcpPeer(() => {});
    const rpc = new AcpRpc(peer.transport);
    const endings: TurnEnding[] = [];
    const turn = new AcpTurn({
      providerName: "Google Antigravity",
      suspendedUrl: null,
      stopMs: 1_000,
      started: () => {},
      overdue: () => {},
      ended: (ending) => {
        endings.push(ending);
      },
    });
    const read: string[] = [];
    const message = (text: string) => async (): Promise<ContentBlock[]> => {
      read.push(text);
      return await Promise.resolve([{ type: "text", text }]);
    };

    turn.begin({ rpc, sessionId: AGY_SESSION }, message("Count to sixty"));
    expect(await until(() => sent(peer, "session/prompt").length === 1, 1_000)).toBe(true);
    turn.stop();
    expect(turn.steer(message("Say BANANA"))).toBe(false);
    peer.reply(sent(peer, "session/prompt")[0]?.id, { stopReason: "cancelled" });
    await turn.ended;

    expect(read).toEqual(["Count to sixty"]);
    expect(sent(peer, "session/cancel")).toHaveLength(1);
    expect(endings).toEqual([{
      outcome: "interrupted",
      failure: null,
      result: { stopReason: "cancelled" },
      resetSession: false,
    }]);
    await rpc.close();
  });
});
