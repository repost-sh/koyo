import { mkdirSync, readdirSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";

import { getSessionMessages, listSubagents } from "@anthropic-ai/claude-agent-sdk";
import { afterEach, expect, test } from "bun:test";

import { handOver, type Kept } from "../../src/move/handover";
import { takeIn } from "../../src/move/takein";
import type { Arrival } from "../../src/protocol/arrival";
import { Handed } from "../../src/protocol/moves";
import { claudeConversations } from "../../src/providers/claude/conversations";
import { Store } from "../../src/store/store";
import { thread } from "../support/records";
import { removeScratch, scratch } from "../support/scratch";

const SESSION = "6d1f0c2a-35b7-4c9e-8f0a-2b1c3d4e5f60";
const SUBAGENT = "a1b2c3d4e5f6a7b8c";

const stores: Store[] = [];
const configDir = process.env["CLAUDE_CONFIG_DIR"];
afterEach(() => {
  if (configDir === undefined) {
    delete process.env["CLAUDE_CONFIG_DIR"];
  } else {
    process.env["CLAUDE_CONFIG_DIR"] = configDir;
  }
  for (const store of stores.splice(0)) {
    store.close();
  }
  removeScratch();
});

/** An entry of a transcript, and the one it answers. */
interface Said {
  readonly uuid: string;
  readonly parent: string | null;
}

/** A line of a Claude Code transcript, as its CLI writes one. */
function entry(cwd: string, said: Said): string {
  const role = said.parent === null ? "user" : "assistant";
  const content = role === "user"
    ? "Where is the ledger's rounding?"
    : [{ type: "text", text: "In src/ledger/settle.ts, line 42." }];
  return JSON.stringify({
    parentUuid: said.parent,
    isSidechain: false,
    type: role,
    message: { role, content },
    uuid: said.uuid,
    timestamp: "2026-12-07T10:00:00.000Z",
    sessionId: SESSION,
    cwd,
  });
}

/** Where a host keeps its chats, with Claude's conversations. */
function kept(dir: string): Kept {
  const store = Store.open(":memory:");
  stores.push(store);
  const attachments = join(dir, "attachments");
  return { store, attachments, conversations: () => claudeConversations };
}

test("a Claude conversation taken in under another folder is found there by the SDK, its "
  + "subagents' too, and removed from where it was", async () => {
  const dir = scratch();
  process.env["CLAUDE_CONFIG_DIR"] = join(dir, "claude");
  const was = join(dir, "mac", "ledger");
  const is = join(dir, "buildbox", `fix-login-${"long".repeat(60)}`);
  mkdirSync(was, { recursive: true });
  mkdirSync(is, { recursive: true });
  const filed = claudeConversations.folder(was);
  mkdirSync(join(filed, SESSION, "subagents"), { recursive: true });
  const question = { uuid: crypto.randomUUID(), parent: null };
  const answer = { uuid: crypto.randomUUID(), parent: question.uuid };
  const transcript = `${entry(was, question)}\n${entry(was, answer)}\n`;
  writeFileSync(join(filed, `${SESSION}.jsonl`), transcript);
  writeFileSync(join(filed, SESSION, "subagents", `agent-${SUBAGENT}.jsonl`), entry(was, question));
  expect(await getSessionMessages(SESSION, { dir: was })).toHaveLength(2);
  const [from, to] = [kept(dir), kept(dir)];
  const chat = { ...thread(), cwd: was, provider: "claude", sessionId: SESSION };
  from.store.commit(chat.id, { thread: chat });
  const arrival: Arrival = {
    from: { host: "Ana's MacBook Pro", system: "macOS", folder: was },
    to: { host: "buildbox", system: "Linux", folder: is },
    files: [],
  };

  for (const piece of handOver(from, was)) {
    takeIn({ ...to, announce: () => {} }, arrival, Handed.parse(JSON.parse(JSON.stringify(piece))));
  }

  expect(basename(claudeConversations.folder(is))).toMatch(/^[a-zA-Z0-9-]{200}-[0-9a-z]+$/u);
  const messages = await getSessionMessages(SESSION, { dir: is });
  expect(messages.map((message) => message.uuid)).toStrictEqual([question.uuid, answer.uuid]);
  expect(await listSubagents(SESSION, { dir: is })).toStrictEqual([SUBAGENT]);
  claudeConversations.remove(SESSION, was);
  expect(readdirSync(filed)).toStrictEqual([]);
  expect(await getSessionMessages(SESSION, { dir: is })).toHaveLength(2);
});
