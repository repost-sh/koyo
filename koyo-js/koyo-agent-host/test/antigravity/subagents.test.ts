import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { afterEach, describe, expect, test } from "bun:test";

import { AntigravityObserver } from "../../src/providers/antigravity/subagents";
import { TranscriptTailer } from "../../src/providers/antigravity/transcript";
import type { SubagentEvent } from "../../src/providers/provider";
import { Sink } from "../support/provider";
import { removeScratch, scratch } from "../support/scratch";

afterEach(removeScratch);

function writeTranscript(home: string, conversationId: string, lines: readonly object[]): string {
  const dir = join(
    home,
    ".gemini",
    "antigravity-cli",
    "brain",
    conversationId,
    ".system_generated",
    "logs",
  );
  mkdirSync(dir, { recursive: true });
  const file = join(dir, "transcript_full.jsonl");
  writeFileSync(file, `${lines.map((line) => JSON.stringify(line)).join("\n")}\n`);
  return file;
}

describe("TranscriptTailer", () => {
  test("projects planner reasoning, tools, outputs, usage, and idle summary", async () => {
    const home = scratch();
    const conv = "11111111-1111-4111-8111-111111111111";
    const file = writeTranscript(home, conv, [
      {
        step_index: 1,
        type: "PLANNER_RESPONSE",
        status: "DONE",
        model: "gemini-helium-high",
        input_tokens: 1200,
        output_tokens: 300,
        thinking: "Checking tests first",
        tool_calls: [{ name: "read_file", args: { Path: "/repo/a.ts" } }],
      },
      {
        step_index: 2,
        type: "GENERIC",
        status: "DONE",
        exit_code: 0,
        content: "Created At: 2026-12-31\nCompleted At: 2026-12-31\nexport const x = 1;",
      },
    ]);

    const events: SubagentEvent[] = [];
    let idleSummary: string | null | undefined;
    const brainDir = join(home, ".gemini", "antigravity-cli", "brain", conv);
    const tailer = new TranscriptTailer("sub-1", brainDir, {
      emit: (event) => {
        events.push(event);
      },
      onIdle: (summary) => {
        idleSummary = summary;
      },
    });
    await tailer.poll();

    expect(
      events.some((e) => e.type === "subagent.changed" && e.change.model === "gemini-helium-high"),
    ).toBe(true);
    expect(events.some((e) => e.type === "subagent.event" && e.event.type === "item.started"))
      .toBe(true);
    expect(events.some((e) =>
      e.type === "subagent.event"
      && e.event.type === "item.updated"
      && e.event.item.kind === "tool"
      && e.event.item.payload.output === "export const x = 1;"))
      .toBe(true);
    expect(idleSummary).toBeUndefined();

    writeFileSync(file, `${JSON.stringify({
      step_index: 3,
      type: "PLANNER_RESPONSE",
      status: "DONE",
      content: "All checks passed.",
    })}\n`, { flag: "a" });
    await tailer.poll();
    expect(idleSummary).toBe("All checks passed.");
    tailer.stop();
  });
});

describe("AntigravityObserver", () => {
  test("maps invoke_subagent, manage_subagents, run_workflow, schedule, and swarm workers",
    async () => {
      const home = scratch();
      const parentId = "22222222-2222-4222-8222-222222222222";
      const childId = "33333333-3333-4333-8333-333333333333";
      const workerId = "44444444-4444-4444-8444-444444444444";
      const sink = new Sink();
      const observer = new AntigravityObserver(sink, () => null);
      observer.onSession(parentId, { HOME: home });

      expect(observer.onTool({
        toolCallId: "tc-sub",
        title: "invoke_subagent",
        rawInput: {
          TypeName: "research",
          Role: "Codebase Researcher",
          Prompt: "Find callers",
          Model: "flash",
        },
        status: "in_progress",
      }, "running")).toBe(true);
      expect(sink.of("subagent.started")[0]).toMatchObject({
        key: "tc-sub",
        subagent: { description: "Codebase Researcher", agentType: "research", model: "flash" },
      });

      observer.onTool({
        toolCallId: "tc-sub",
        title: "invoke_subagent",
        rawOutput: { conversationId: childId },
        status: "completed",
      }, "completed");
      observer.onTool({
        toolCallId: "tc-kill",
        title: "manage_subagents",
        rawInput: { Action: "kill", ConversationIds: [childId] },
        status: "completed",
      }, "completed");
      expect(sink.of("subagent.ended")[0]).toMatchObject({
        key: "tc-sub",
        outcome: "interrupted",
      });

      expect(observer.onTool({
        toolCallId: "tc-wf",
        title: "run_workflow",
        rawInput: { Description: "Lint all packages" },
        status: "in_progress",
      }, "running")).toBe(true);
      expect(sink.of("background").at(-1)?.tasks).toBe(1);
      observer.onTool({
        toolCallId: "tc-wf",
        title: "run_workflow",
        rawOutput: "OK",
        status: "completed",
      }, "completed");
      expect(sink.of("background").at(-1)?.tasks).toBe(0);

      observer.onTool({
        toolCallId: "tc-sched",
        title: "schedule",
        status: "completed",
      }, "completed");
      expect(sink.of("background").at(-1)?.tasks).toBe(1);

      const swarmDir = join(
        home,
        ".gemini",
        "antigravity-cli",
        "brain",
        parentId,
        ".system_generated",
        "swarm",
      );
      mkdirSync(swarmDir, { recursive: true });
      writeFileSync(join(swarmDir, "members.json"), JSON.stringify({
        title: "Refactor",
        members: {
          coordinator: { conversation_id: parentId, role: "coordinator", killed: false },
          parser: {
            conversation_id: workerId,
            role: "worker",
            workspace_mode: "share",
            wake_mode: "working",
            applied_model: "gemini-helium-high",
            killed: false,
          },
        },
      }));
      writeFileSync(join(swarmDir, "plan.json"), JSON.stringify({
        goal: { title: "Refactor lexer", line: "Split parser cleanly." },
        tasks: { parser: "Rewrite lexer" },
        threads: [{ id: "t-1", title: "Lexer", goal: "Pass lexer tests", tasks: ["parser"] }],
      }));
      writeFileSync(join(swarmDir, "board.jsonl"), `${JSON.stringify({
        seq: 1,
        agent: "parser",
        text: "Updated lexer.\nScreenshot: /tmp/shot.png | After lexer layout",
      })}\n`);
      const brainDir = join(home, ".gemini", "antigravity-cli", "brain", parentId);
      const artifactPath = join(brainDir, "implementation_plan.md");
      writeFileSync(artifactPath, "# Implementation Plan\n\nDetails here.\n");
      observer.onTool({
        toolCallId: "tc-art",
        title: "write_file",
        rawInput: {
          Path: artifactPath,
          ArtifactMetadata: { Summary: "Plan summary", UserFacing: true, RequestFeedback: true },
        },
        status: "completed",
      }, "completed");
      await observer.pollSwarm();
      await observer.pollArtifacts();

      const swarmStart = sink.of("subagent.started").find((e) => e.key === "swarm:parser");
      expect(swarmStart?.subagent).toMatchObject({
        description: "parser · Rewrite lexer",
        agentType: "swarm:share",
        model: "gemini-helium-high",
      });
      const swarmEvent = sink.of("swarm").at(-1)?.swarm;
      expect(swarmEvent).toMatchObject({
        title: "Refactor",
        goal: { title: "Refactor lexer", line: "Split parser cleanly." },
        screenshots: [{
          path: "/tmp/shot.png",
          caption: "After lexer layout",
          author: "parser",
          seq: 1,
        }],
      });
      const artifacts = sink.of("artifacts").at(-1)?.artifacts ?? [];
      expect(artifacts[0]).toMatchObject({
        path: artifactPath,
        title: "Implementation Plan",
        summary: "Plan summary",
        requestFeedback: true,
      });
      observer.dispose();
    });
});
