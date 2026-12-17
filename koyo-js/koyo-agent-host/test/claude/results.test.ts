import { describe, expect, test } from "bun:test";

import type { Usage } from "../../src/protocol/model";
import {
  classify,
  compactPoint,
  type Signs,
  summed,
} from "../../src/providers/claude/results";
import { failed, MODEL, success, WINDOW } from "../fixtures/claude/frames";

const QUIET: Signs = {
  authFailed: false,
  overloaded: false,
  limited: null,
  interrupted: false,
  answered: null,
  lastText: null,
};

describe("a result", () => {
  test("that completed completes the turn", () => {
    expect(classify(success(["p1"]), QUIET, null, "person"))
      .toEqual({ outcome: "completed", failure: null });
  });

  test("of subtype success with is_error fails it, whatever its subtype says", () => {
    const text = "API Error: 400 bad request";
    const result = success(["p1"], { isError: true, text });
    expect(classify(result, QUIET, null, "person")).toEqual({
      outcome: "failed",
      failure: {
        kind: "api",
        message: "API Error: 400 bad request",
        retryAt: null,
        actionUrl: null,
      },
    });
  });

  test("with an API status of 429 is a usage limit, with the time a rate-limit event gave", () => {
    const result = success(["p1"], { apiStatus: 429, text: "Rate limited" });
    const retryAt = "2026-11-05T08:00:00.000Z";
    expect(classify(result, { ...QUIET, limited: { retryAt } }, null, "person")).toEqual({
      outcome: "failed",
      failure: {
        kind: "usage_limit",
        message: "Claude's usage limit is reached.",
        retryAt,
        actionUrl: null,
      },
    });
  });

  test("with an API status of 529 is Claude overloaded", () => {
    expect(classify(success(["p1"], { apiStatus: 529 }), QUIET, null, "person").failure?.kind)
      .toBe("overloaded");
  });

  test("of an error terminal reason fails, even when nothing else says so", () => {
    const tooLong = success(["p1"], { terminal: "prompt_too_long", text: "" });
    expect(classify(tooLong, QUIET, null, "person")).toEqual({
      outcome: "failed",
      failure: {
        kind: "api",
        message: "Claude stopped: prompt too long.",
        retryAt: null,
        actionUrl: null,
      },
    });
    const blocked = success(["p1"], { terminal: "blocking_limit" });
    expect(classify(blocked, QUIET, null, "person").failure?.kind)
      .toBe("usage_limit");
  });

  test("after a login failure given no token says what can be done where it runs", () => {
    const result = success(["p1"], { isError: true, text: "Invalid API key" });
    const refused = { ...QUIET, authFailed: true };
    expect(classify(result, refused, null, "person").failure?.message)
      .toBe("Sign in to Claude again.");
    expect(classify(result, refused, null, "copy").failure).toEqual({
      kind: "auth",
      message: "Add a Claude account in Settings → Accounts.",
      retryAt: null,
      actionUrl: null,
    });
  });

  test("aborted while streaming or running tools interrupts the turn", () => {
    const streaming = failed(["p1"], ["[ede_diagnostic] result_type=user"], "aborted_streaming");
    expect(classify(streaming, QUIET, null, "person"))
      .toEqual({ outcome: "interrupted", failure: null });
    const aborted = failed(["p1"], [], "aborted_tools");
    expect(classify(aborted, QUIET, null, "person").outcome).toBe("interrupted");
  });

  test("of an error during a stop the person asked for interrupts the turn", () => {
    const aborted = failed(["p1"], ["Request was aborted."]);
    expect(classify(aborted, { ...QUIET, interrupted: true }, null, "person"))
      .toEqual({ outcome: "interrupted", failure: null });
  });

  test("of an error says what went wrong, without the CLI's diagnostic lines", () => {
    const result = failed(["p1"], ["[ede_diagnostic] result_type=user", "The tool crashed."]);
    expect(classify(result, QUIET, null, "person").failure).toEqual({
      kind: "api",
      message: "The tool crashed.",
      retryAt: null,
      actionUrl: null,
    });
  });

  test("echoing a completed end_turn answer completes despite a stray is_error flag", () => {
    const answer = "I recommend building Dismiss all.";
    const result = success(["p1"], { isError: true, text: answer });
    expect(classify(result, { ...QUIET, answered: answer, lastText: answer }, null, "person"))
      .toEqual({ outcome: "completed", failure: null });
    const withStatus = success(["p1"], { isError: true, apiStatus: 500, text: answer });
    expect(classify(withStatus, { ...QUIET, answered: answer, lastText: answer }, null, "person"))
      .toEqual({
        outcome: "failed",
        failure: {
          kind: "api",
          message: "Claude's API answered with HTTP 500.",
          retryAt: null,
          actionUrl: null,
        },
      });
  });

  test("failing mid-turn does not echo an earlier assistant text as the failure message", () => {
    const interim = "I'll trace how matches are stored.";
    const result = success(["p1"], { terminal: "prompt_too_long", text: interim });
    expect(classify(result, { ...QUIET, lastText: interim }, null, "person"))
      .toEqual({
        outcome: "failed",
        failure: {
          kind: "api",
          message: "Claude stopped: prompt too long.",
          retryAt: null,
          actionUrl: null,
        },
      });
  });
});

describe("the context window", () => {
  test("is the model's, less the 33k Claude Code keeps to compact in", () => {
    expect(compactPoint(success(["p1"]).modelUsage, MODEL)).toBe(WINDOW - 33_000);
    expect(compactPoint(success(["p1"], { window: 200_000 }).modelUsage, "other")).toBe(167_000);
    expect(compactPoint({}, MODEL)).toBeNull();
  });
});

describe("usage", () => {
  test("of a turn a steer continued is both results'", () => {
    const one: Usage = {
      inputTokens: 2,
      outputTokens: 100,
      cacheReadTokens: 0,
      cacheCreationTokens: 28_000,
      costUsd: 0.01,
      contextTokens: 28_102,
      contextWindow: 967_000,
    };
    const two: Usage = { ...one, inputTokens: 3, costUsd: 0.02, contextTokens: 28_300 };
    expect(summed(one, two)).toEqual({
      inputTokens: 5,
      outputTokens: 200,
      cacheReadTokens: 0,
      cacheCreationTokens: 56_000,
      costUsd: 0.03,
      contextTokens: 28_300,
      contextWindow: 967_000,
    });
  });
});
