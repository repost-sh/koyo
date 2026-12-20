import { afterEach, describe, expect, test } from "bun:test";

import type { Item } from "../src/protocol/model";
import { answer, UNTIL_STOPPED } from "../src/providers/fake-answer";
import { closeHarnesses, type Harness, harness, prompt } from "./support/actor";
import { settle } from "./support/wait";

afterEach(closeHarnesses);

/** The thread's thinking, the one reasoning item a turn of the fake's shows. */
function thinking(chats: Harness): Item | undefined {
  return chats.items().find((item) => item.kind === "reasoning");
}

describe("the fake's turn that works until it's stopped", () => {
  test("thinks for as long as it isn't stopped, then ends interrupted, its thinking with it",
    async () => {
      const chats = harness();
      chats.actor.send(prompt(UNTIL_STOPPED), "auto");
      const session = chats.provider.session;
      const turn = session.turns.at(-1);
      if (turn === undefined) {
        throw new Error("No turn was started.");
      }
      answer(session, turn);
      await settle();
      expect(chats.rows().runs.at(0)?.status).toBe("running");
      expect(thinking(chats)?.status).toBe("running");
      chats.actor.stop(false);
      expect(chats.rows().runs.at(0)?.status).toBe("stopping");
      await settle();
      expect(session.interrupts).toBe(1);
      expect(chats.rows().runs.at(0)?.status).toBe("interrupted");
      expect(thinking(chats)?.status).toBe("interrupted");
    });
});
