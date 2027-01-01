import { writeFileSync } from "node:fs";
import { join } from "node:path";

import { afterEach, describe, expect, test } from "bun:test";

import { diffHunks, previewChange } from "../../src/providers/acp/diff";
import {
  acpValueForEffort,
  catalogFromAcp,
  effortFromAcp,
  mapPlan,
  mapToolCall,
  promptBlocks,
} from "../../src/providers/acp/mapping";
import {
  accountLimitsFromWindows,
  classifyAcpFailure,
  limitWindowFrom,
  parseRetryAt,
  usageFromAcp,
} from "../../src/providers/acp/results";
import { RpcError } from "../../src/providers/acp/rpc";
import { versionAtLeast } from "../../src/providers/shared/environment";
import { preparePrompt } from "../../src/providers/shared/prompts";
import { removeScratch, scratch } from "../support/scratch";

afterEach(removeScratch);

describe("ACP diff synthesis", () => {
  test("creates a single added hunk for a new file and a deleted hunk for removal", () => {
    expect(diffHunks(null, "a\nb\n")).toEqual([{
      oldStart: 0,
      oldLines: 0,
      newStart: 1,
      newLines: 2,
      lines: ["+a", "+b"],
    }]);
    expect(diffHunks("old\n", "")).toEqual([{
      oldStart: 1,
      oldLines: 1,
      newStart: 0,
      newLines: 0,
      lines: ["-old"],
    }]);
    expect(diffHunks("same\n", "same\n")).toEqual([]);
  });

  test("groups nearby edits with context lines and builds focused approval previews", () => {
    const before = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10"].join("\n");
    const after = ["1", "2", "THREE", "4", "5", "6", "7", "8", "NINE", "10"].join("\n");
    const hunks = diffHunks(before, after);
    expect(hunks.length).toBeGreaterThanOrEqual(1);
    const flat = hunks.flatMap((hunk) => hunk.lines);
    expect(flat).toContain("-3");
    expect(flat).toContain("+THREE");
    expect(flat).toContain("-9");
    expect(flat).toContain("+NINE");
    expect(previewChange("a\nb\nc", "a\nB\nc")).toEqual(["-b", "+B"]);
  });
});

describe("ACP catalog and version helpers", () => {
  test("maps grouped configOptions for models, thought levels and commands", () => {
    const catalog = catalogFromAcp({
      configOptions: [
        {
          id: "model",
          category: "model",
          currentValue: "gemini-4-neon",
          options: [
            {
              group: "gemini",
              name: "Gemini 4",
              options: [
                { value: "gemini-4-neon", name: "Gemini 4 Neon" },
                { value: "gemini-4-carbon", name: "Gemini 4 Carbon" },
              ],
            },
          ],
        },
        {
          id: "thought_level",
          category: "thought_level",
          currentValue: "high",
          options: [
            { value: "minimal", name: "Low" },
            { value: "medium", name: "Medium" },
            { value: "high", name: "High" },
            { value: "xhigh", name: "Extra High" },
          ],
        },
      ],
      commands: [{ name: "review", description: "Review diff", input: { hint: "<branch>" } }],
      defaultMode: "ask",
    });
    expect(catalog.defaultModel).toBe("gemini-4-neon");
    expect(catalog.defaultMode).toBe("ask");
    expect(catalog.models).toEqual([
      {
        id: "gemini-4-neon",
        name: "Gemini 4 Neon",
        label: "Gemini 4 Neon",
        runs: null,
        efforts: ["low", "medium", "high", "xhigh"],
        fast: false,
        auto: false,
      },
      {
        id: "gemini-4-carbon",
        name: "Gemini 4 Carbon",
        label: "Gemini 4 Carbon",
        runs: null,
        efforts: ["low", "medium", "high", "xhigh"],
        fast: false,
        auto: false,
      },
    ]);
    expect(catalog.commands).toEqual([
      { name: "review", description: "Review diff", argumentHint: "<branch>" },
    ]);
    expect(effortFromAcp("minimal")).toBe("low");
    expect(acpValueForEffort("low", {
      id: "thought_level",
      options: [{ value: "minimal", name: "Low" }, { value: "high", name: "High" }],
    })).toBe("minimal");
  });

  test("infers per-model efforts and effort-less Orchestrator models from legacy availableModels",
    () => {
      const catalog = catalogFromAcp({
        configOptions: [
          {
            id: "model",
            category: "model",
            currentValue: "gemini-4-neon",
            options: [
              { value: "gemini-4-neon", name: "Gemini Neon" },
              { value: "gemini-4-carbon", name: "Gemini Carbon" },
              { value: "gemini-pro-orchestrator-neon", name: "Orchestrator (Neon)" },
            ],
          },
          {
            id: "thought_level",
            category: "thought_level",
            currentValue: "high",
            options: [
              { value: "low", name: "Low" },
              { value: "medium", name: "Medium" },
              { value: "high", name: "High" },
              { value: "xhigh", name: "Extra" },
            ],
          },
        ],
        legacyModels: {
          currentModelId: "gemini-4-neon-high",
          availableModels: [
            { modelId: "gemini-4-neon-high", name: "Gemini Neon (High)" },
            { modelId: "gemini-4-neon-xhigh", name: "Gemini Neon (XHigh)" },
            { modelId: "gemini-4-neon-low", name: "Gemini Neon (Low)" },
            { modelId: "gemini-4-carbon-high", name: "Gemini Carbon (High)" },
            { modelId: "gemini-4-carbon-medium", name: "Gemini Carbon (Medium)" },
            { modelId: "gemini-pro-orchestrator-neon", name: "Orchestrator (Neon)" },
          ],
        },
      });
      expect(catalog.models.map((m) => ({ id: m.id, efforts: m.efforts }))).toEqual([
        { id: "gemini-4-neon", efforts: ["low", "high", "xhigh"] },
        { id: "gemini-4-carbon", efforts: ["medium", "high"] },
        { id: "gemini-pro-orchestrator-neon", efforts: [] },
      ]);
    });

  test("marks a model fast when Grok lists Speed on that model", () => {
    const catalog = catalogFromAcp({
      configOptions: [
        {
          id: "model",
          category: "model",
          currentValue: "grok-4.7",
          options: [
            { value: "grok-4.7", name: "Grok 4.7" },
            { value: "default", name: "Auto" },
          ],
        },
        {
          id: "fast",
          currentValue: "false",
          options: [{ value: "false", name: "Standard" }, { value: "true", name: "Fast" }],
        },
      ],
      legacyModels: {
        currentModelId: "grok-4.7",
        availableModels: [
          {
            modelId: "grok-4.7",
            name: "Grok 4.7",
            _meta: { modelOptions: [{ id: "fast" }] },
          },
          { modelId: "default", name: "Auto" },
        ],
      },
    });
    expect(catalog.models.map((model) => ({ id: model.id, fast: model.fast }))).toEqual([
      { id: "grok-4.7", fast: true },
      { id: "default", fast: false },
    ]);
  });

  test("falls back to legacy SessionModels and compares semver versions", () => {
    const catalog = catalogFromAcp({
      legacyModels: {
        currentModelId: "gemini-2.5-pro",
        availableModels: [{ modelId: "gemini-2.5-pro", name: "Gemini 2.5 Pro" }],
      },
    });
    expect(catalog.defaultModel).toBe("gemini-2.5-pro");
    expect(catalog.models.map((model) => model.id)).toEqual(["gemini-2.5-pro"]);
    expect(versionAtLeast("1.5.1", 1, 5, 0)).toBe(true);
    expect(versionAtLeast("1.5.0", 1, 5, 1)).toBe(false);
    expect(versionAtLeast("2.0.0-beta.1", 1, 5, 1)).toBe(true);
    expect(versionAtLeast(null, 1, 5, 0)).toBe(false);
  });
});

describe("ACP items, prompts, usage and failures", () => {
  test("merges tool_call and tool_call_update keeping prior label and family on null kind", () => {
    const started = mapToolCall({
      toolCallId: "tc-1",
      title: "Edit src/app.ts",
      kind: "edit",
      status: "in_progress",
      locations: [{ path: "src/app.ts", line: 10 }],
      rawInput: { path: "src/app.ts" },
    });
    expect(started.body.payload).toMatchObject({
      family: "edit",
      label: "Edit src/app.ts",
      files: ["src/app.ts"],
      patch: null,
    });
    const updated = mapToolCall({
      toolCallId: "tc-1",
      kind: null,
      status: "completed",
      content: [{ type: "diff", path: "src/app.ts", oldText: "a\n", newText: "b\n" }],
    }, started.body);
    expect(updated.status).toBe("completed");
    expect(updated.body.payload.family).toBe("edit");
    expect(updated.body.payload.label).toBe("Edit src/app.ts");
    expect(updated.body.payload.patch).toHaveLength(1);
    const declined = mapToolCall({ toolCallId: "tc-1", status: "failed" }, started.body, true);
    expect(declined.status).toBe("declined");
  });

  test("maps plan entries, prompt attachments, usage and quota buckets", async () => {
    expect(mapPlan([
      { content: "Inspect", status: "completed" },
      { content: "Patch", status: "in_progress" },
    ])).toEqual({
      kind: "todos",
      payload: {
        todos: [
          { text: "Inspect", status: "completed" },
          { text: "Patch", status: "in_progress" },
        ],
      },
    });
    const dir = scratch();
    const imgPath = join(dir, "pic.png");
    const txtPath = join(dir, "notes.txt");
    writeFileSync(imgPath, Buffer.from([1, 2, 3]));
    writeFileSync(txtPath, "hello");
    const prepared = await preparePrompt({
      promptId: "0193a2f0-6c1e-7b3a-9f21-4d5e6f708192",
      text: "Check these",
      attachments: [
        { path: imgPath, mime: "image/png" },
        { path: txtPath, mime: "text/plain" },
      ],
      compact: false,
    }, true);
    expect(promptBlocks(prepared)).toEqual([
      { type: "image", mimeType: "image/png", data: Buffer.from([1, 2, 3]).toString("base64") },
      { type: "text", text: `Check these\n[Attached file: ${txtPath}]` },
    ]);
    const pdfPath = join(dir, "spec.pdf");
    const mp3Path = join(dir, "note.mp3");
    writeFileSync(pdfPath, Buffer.from("%PDF-1.7"));
    writeFileSync(mp3Path, Buffer.from("ID3"));
    const multimodal = await preparePrompt({
      promptId: "0193a2f0-6c1e-7b3a-9f21-4d5e6f708193",
      text: "Review media",
      attachments: [
        { path: mp3Path, mime: "application/octet-stream" },
        { path: pdfPath, mime: "application/octet-stream" },
      ],
      compact: false,
    }, { images: true, audio: true, embeddedContext: true });
    expect(promptBlocks(multimodal)).toEqual([
      { type: "audio", mimeType: "audio/mpeg", data: Buffer.from("ID3").toString("base64") },
      {
        type: "resource",
        resource: {
          uri: `file://${pdfPath}`,
          mimeType: "application/pdf",
          blob: Buffer.from("%PDF-1.7").toString("base64"),
        },
      },
      { type: "text", text: "Review media" },
    ]);

    expect(usageFromAcp(undefined, {
      sessionUpdate: "usage_update",
      used: 12_000,
      size: 1_000_000,
      cost: { amount: 0.04, currency: "USD" },
      usage: { inputTokens: 8000, outputTokens: 4000, cachedReadTokens: 1000 },
    })).toEqual({
      inputTokens: 8000,
      outputTokens: 4000,
      cacheReadTokens: 1000,
      cacheCreationTokens: 0,
      costUsd: 0.04,
      contextTokens: 12_000,
      contextWindow: 1_000_000,
    });

    const limits = accountLimitsFromWindows("antigravity", {
      fiveHour: limitWindowFrom({ remainingFraction: 0, resetsAt: "2026-11-28T15:00:00Z" }),
      sevenDay: limitWindowFrom({ remainingFraction: 0.8, resetsAt: "2026-12-02T00:00:00Z" }),
    });
    expect(limits).toMatchObject({
      provider: "antigravity",
      status: "rejected",
      window: "five_hour",
      utilization: 1,
      resetsAt: "2026-11-28T15:00:00.000Z",
    });
  });

  test("classifies auth, suspended, usage_limit and overloaded ACP errors", () => {
    const ctx = { providerName: "Google Antigravity", suspendedUrl: "https://example.com/appeal" };
    expect(classifyAcpFailure(new RpcError(-32000, "Authentication required"), ctx))
      .toMatchObject({ kind: "auth", actionUrl: null });
    expect(classifyAcpFailure(new Error("403 PERMISSION_DENIED: Account suspended"), ctx))
      .toMatchObject({ kind: "suspended", actionUrl: "https://example.com/appeal" });
    expect(classifyAcpFailure(new Error("429 RESOURCE_EXHAUSTED retry after 60s"), ctx))
      .toMatchObject({ kind: "usage_limit" });
    expect(parseRetryAt("retry in 30s", 1_700_000_000_000))
      .toBe(new Date(1_700_000_030_000).toISOString());
    expect(classifyAcpFailure(new Error("503 Service Unavailable"), ctx))
      .toMatchObject({ kind: "overloaded" });
  });
});
