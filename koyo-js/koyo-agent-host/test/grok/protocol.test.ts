import { describe, expect, test } from "bun:test";

import type { RequestPayload, Response } from "../../src/protocol/model";
import type { CustomRequestContext } from "../../src/providers/acp/hooks";
import { handleGrokRequest } from "../../src/providers/grok/protocol";
import type { SessionSink } from "../../src/providers/provider";

function makeContext(
  onAsk: (payload: RequestPayload) => Response,
  cwd = "/work/demo",
): CustomRequestContext {
  const sink: SessionSink = {
    event: () => {},
    ask: async (payload) => await Promise.resolve(onAsk(payload)),
    plan: {
      update: async () => await Promise.resolve({ refused: false, text: "" }),
      current: () => null,
      sync: () => {},
    },
  };
  return {
    sink,
    signal: new AbortController().signal,
    cwd,
    parseElicitation: undefined,
  };
}

describe("handleGrokRequest", () => {
  test("maps _x.ai/ask_user_question to Koyo question prompt and formats answers", async () => {
    let seen: RequestPayload | undefined;
    const ctx = makeContext((payload) => {
      seen = payload;
      return { kind: "question", answers: { q1: ["PostgreSQL"] } };
    });
    const result = await handleGrokRequest("_x.ai/ask_user_question", {
      questions: [
        {
          id: "q1",
          header: "Database",
          question: "Which database?",
          options: [{ label: "PostgreSQL", description: "Relational" }],
        },
      ],
    }, ctx);
    expect(seen).toMatchObject({ kind: "question", live: true });
    expect(result).toEqual({
      outcome: "accepted",
      answers: { "Which database?": "PostgreSQL" },
    });
  });

  test("maps _x.ai/exit_plan_mode to approval with feedback", async () => {
    const ctx = makeContext(() => ({
      kind: "approval",
      decision: "deny",
      message: "Keep the migration separate",
    }));
    const result = await handleGrokRequest("_x.ai/exit_plan_mode", {
      planContent: "1. Refactor provider\n2. Run tests",
    }, ctx);
    expect(result).toEqual({
      approved: false,
      outcome: "rejected",
      feedback: "Keep the migration separate",
    });
  });

  test("auto-trusts active workspace cwd and asks for external folders", async () => {
    let asked = false;
    const ctx = makeContext(() => {
      asked = true;
      return { kind: "approval", decision: "allow", message: null };
    }, "/work/demo");
    expect(await handleGrokRequest("_x.ai/folder_trust/request", {
      folder: "/work/demo",
    }, ctx)).toEqual({ trusted: true, outcome: "trusted" });
    expect(asked).toBe(false);

    expect(await handleGrokRequest("_x.ai/folder_trust/request", {
      folder: "/other/repo",
    }, ctx)).toEqual({ trusted: true, outcome: "trusted" });
    expect(asked).toBe(true);
  });

  test("forwards _x.ai/mcp/elicit through Koyo elicitation flow", async () => {
    const ctx = makeContext(() => ({
      kind: "question",
      answers: { token: ["abc123"] },
    }));
    const result = await handleGrokRequest("_x.ai/mcp/elicit", {
      serverName: "github",
      message: "Enter token",
      requestedSchema: {
        type: "object",
        properties: { token: { type: "string" } },
        required: ["token"],
      },
    }, ctx);
    expect(result).toEqual({ action: "accept", content: { token: "abc123" } });
  });
});
