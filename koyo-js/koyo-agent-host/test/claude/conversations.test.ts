import { randomBytes } from "node:crypto";
import { mkdirSync, readdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";

import { getSessionMessages, listSubagents } from "@anthropic-ai/claude-agent-sdk";
import { afterEach, describe, expect, test } from "bun:test";

import { CliChats } from "../../src/cli/chats";
import { handOver, type Kept } from "../../src/move/handover";
import { Moves } from "../../src/move/moves";
import { takeIn } from "../../src/move/takein";
import type { Places } from "../../src/place/place";
import { projectName } from "../../src/place/transcripts";
import type { Arrival } from "../../src/protocol/arrival";
import { ATTACHMENT_PIECE_BYTES } from "../../src/protocol/model";
import type { Handed } from "../../src/protocol/moves";
import { claudeConversations } from "../../src/providers/claude/conversations";
import { FakeProvider } from "../../src/providers/fake";
import type { Conversations } from "../../src/providers/provider";
import { NOTHING } from "../../src/providers/shared/given";
import { Store } from "../../src/store/store";
import { Pictures } from "../../src/threads/renditions";
import { Threads } from "../../src/threads/threads";
import { PLACES } from "../support/places";
import { thread } from "../support/records";
import { removeScratch, scratch } from "../support/scratch";
import { checkout, server } from "../support/server";
import { overTheWire } from "../support/wire";

const SESSION = "6d1f0c2a-35b7-4c9e-8f0a-2b1c3d4e5f60";
const SUBAGENT = "a1b2c3d4e5f6a7b8c";
const KOYO = "/Applications/Koyo.app/Contents/MacOS/koyo";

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

/** Where a host keeps its chats, with Claude's `conversations`, in the places `places` gives. */
function kept(dir: string, conversations: Conversations, places: Places = PLACES): Kept {
  const store = Store.open(":memory:");
  stores.push(store);
  const attachments = join(dir, "attachments");
  return { store, attachments, conversations: () => conversations, places };
}

/** Every piece of the chats of `cwd` that `from` hands over, each as the wire carries it. */
async function handedOver(from: Kept, cwd: string): Promise<Handed[]> {
  const pieces: Handed[] = [];
  for await (const piece of handOver(from, cwd)) {
    pieces.push(overTheWire(piece));
  }
  return pieces;
}

test("a Claude conversation taken in under another folder is found there by the SDK, its "
  + "subagents' too, and removed from where it was, all in the Claude folder the host runs "
  + "in", async () => {
  const dir = scratch();
  const copy = join(dir, "data", "harnesses", ".claude");
  process.env["CLAUDE_CONFIG_DIR"] = copy;
  const conversations = claudeConversations();
  const was = join(dir, "mac", "ledger");
  const is = join(dir, "buildbox", `fix-login-${"long".repeat(60)}`);
  mkdirSync(was, { recursive: true });
  mkdirSync(is, { recursive: true });
  const filed = await conversations.folder(PLACES.of(was));
  expect(filed.startsWith(join(copy, "projects"))).toBe(true);
  mkdirSync(join(filed, SESSION, "subagents"), { recursive: true });
  const question = { uuid: crypto.randomUUID(), parent: null };
  const answer = { uuid: crypto.randomUUID(), parent: question.uuid };
  const transcript = `${entry(was, question)}\n${entry(was, answer)}\n`;
  writeFileSync(join(filed, `${SESSION}.jsonl`), transcript);
  writeFileSync(join(filed, SESSION, "subagents", `agent-${SUBAGENT}.jsonl`), entry(was, question));
  expect(await getSessionMessages(SESSION, { dir: was })).toHaveLength(2);
  const [from, to] = [kept(dir, conversations), kept(dir, conversations)];
  const chat = { ...thread(), cwd: was, provider: "claude", sessionId: SESSION };
  from.store.commit(chat.id, { thread: chat });
  const arrival: Arrival = {
    from: { host: "Ana's MacBook Pro", system: "macOS", folder: was },
    to: { host: "buildbox", system: "Linux", folder: is },
    files: [],
  };

  for (const piece of await handedOver(from, was)) {
    await takeIn({ ...to, announce: () => {} }, arrival, piece);
  }

  const isFiled = await conversations.folder(PLACES.of(is));
  expect(basename(isFiled)).toMatch(/^[a-zA-Z0-9-]{200}-[0-9a-z]+$/u);
  const messages = await getSessionMessages(SESSION, { dir: is });
  expect(messages.map((message) => message.uuid)).toStrictEqual([question.uuid, answer.uuid]);
  expect(await listSubagents(SESSION, { dir: is })).toStrictEqual([SUBAGENT]);
  await conversations.remove(PLACES.of(was), SESSION);
  expect(readdirSync(filed)).toStrictEqual([]);
  expect(await getSessionMessages(SESSION, { dir: is })).toHaveLength(2);
});

const QUESTION: Said = { uuid: "0b6c1f7e-2d3a-4c5b-8e9f-1a2b3c4d5e6f", parent: null };
const ANSWER: Said = { uuid: "1c7d2a8f-3e4b-4d6c-9fa0-2b3c4d5e6f70", parent: QUESTION.uuid };
/** A tool's result longer than a piece of a hand-over, kept beside the transcript. */
const LONG = randomBytes(ATTACHMENT_PIECE_BYTES + 1000);
/** The files of conversation `SESSION`, by their paths from the folder Claude keeps it in. */
const FILES: readonly [string, string, string] = [
  `${SESSION}.jsonl`,
  `${SESSION}/subagents/agent-${SUBAGENT}.jsonl`,
  `${SESSION}/tool-results/toolu_01.txt`,
];

/** Conversation `SESSION`, started in `cwd`, as Claude keeps it in the folder `folder`. */
function writeConversation(folder: string, cwd: string): void {
  const [transcript, subagent, long] = FILES;
  mkdirSync(join(folder, SESSION, "subagents"), { recursive: true });
  mkdirSync(join(folder, SESSION, "tool-results"), { recursive: true });
  writeFileSync(join(folder, transcript), `${entry(cwd, QUESTION)}\n${entry(cwd, ANSWER)}\n`);
  writeFileSync(join(folder, subagent), entry(cwd, QUESTION));
  writeFileSync(join(folder, long), LONG);
}

/** A folder of this machine's, its chats' Claude folder one of the test's own. */
function folderHere(dir: string): string {
  process.env["CLAUDE_CONFIG_DIR"] = join(dir, "data", "harnesses", ".claude");
  const folder = join(dir, "mac", "ledger");
  mkdirSync(folder, { recursive: true });
  return folder;
}

/** Where a host keeps a Claude chat in `cwd` on conversation `SESSION`. */
function keptChat(dir: string, places: Places, cwd: string): Kept {
  const from = kept(dir, claudeConversations(), places);
  const chat = { ...thread(), cwd, provider: "claude", sessionId: SESSION };
  from.store.commit(chat.id, { thread: chat });
  return from;
}

/** The conversations' pieces of `pieces`. */
function conversationPieces(
  pieces: readonly Handed[],
): Extract<Handed, { kind: "conversation" }>[] {
  return pieces.flatMap((piece) => piece.kind === "conversation" ? [piece] : []);
}

/** A fake provider whose chats' conversations Claude keeps. */
class KeptByClaude extends FakeProvider {
  readonly conversations = claudeConversations();
}

/** A host's chats, in `dir`, of a Claude whose conversations are in the places `places` gives. */
function host(dir: string, places: Places): { readonly store: Store; readonly moves: Moves } {
  const attachments = join(dir, "attachments");
  mkdirSync(attachments, { recursive: true });
  const store = Store.open(join(dir, "host.db"));
  stores.push(store);
  const providers = [new KeptByClaude({ id: "claude" })];
  const now = (): string => new Date().toISOString();
  const machine = join(dir, "machine.json");
  const readings = join(dir, "readings.json");
  const threads = new Threads({
    store, providers, attachments, koyo: KOYO, machine, readings, places, now,
    pictures: Pictures.open(attachments, join(dir, "copies")),
  });
  const cli = new CliChats({ store, threads, files: join(dir, "cli"), places, koyo: {
    program: KOYO,
    dataDir: dir,
    door: null,
  } });
  return { store, moves: new Moves({ store, threads, cli, providers, attachments, places }) };
}

describe("a Claude conversation in a container", () => {
  test("handed over out of it, is the one handed over from here, read there through Koyo's "
    + "helper", async () => {
    const dir = scratch();
    const was = folderHere(dir);
    const on = server(() => NOTHING);
    const there = checkout(on, "ledger-fix");
    const conversations = claudeConversations();
    const inContainer = join(on.claudeHome, "projects", projectName(realpathSync(there)));
    expect(await conversations.folder(on.places.of(there))).toBe(inContainer);
    writeConversation(await conversations.folder(PLACES.of(was)), was);
    writeConversation(inContainer, was);

    const fromHere = conversationPieces(await handedOver(keptChat(dir, PLACES, was), was));
    const fromThere = conversationPieces(await handedOver(keptChat(dir, on.places, there), there));

    const [transcript, subagent, long] = FILES;
    expect(fromHere.map(({ path, offset }) => [path, offset])).toStrictEqual([
      [transcript, 0],
      [subagent, 0],
      [long, 0],
      [long, ATTACHMENT_PIECE_BYTES],
    ]);
    expect(fromThere).toStrictEqual(fromHere);
    const asked = on.runs().map(({ argv }) => argv);
    for (const path of FILES) {
      expect(asked.some((argv) => argv.includes(join(inContainer, path)))).toBe(true);
    }
  });

  test("taken into it, is written where its Claude finds it, through Koyo's helper", async () => {
    const dir = scratch();
    const was = folderHere(dir);
    const on = server(() => NOTHING);
    const there = checkout(on, "fix-login");
    writeConversation(await claudeConversations().folder(PLACES.of(was)), was);
    const to = host(join(dir, "server"), on.places);
    const arrival: Arrival = {
      from: { host: "Ana's MacBook Pro", system: "macOS", folder: was },
      to: { host: "buildbox", system: "Linux", folder: there },
      files: [],
    };

    for (const piece of await handedOver(keptChat(dir, PLACES, was), was)) {
      await to.moves.takeIn(arrival, piece);
    }

    const inContainer = join(on.claudeHome, "projects", projectName(realpathSync(there)));
    expect(readFileSync(join(inContainer, FILES[2])).equals(LONG)).toBe(true);
    const messages = await on.places.of(there).conversation(SESSION);
    expect(messages.map((message) => message.uuid)).toStrictEqual([QUESTION.uuid, ANSWER.uuid]);
    expect(readFileSync(join(inContainer, FILES[1]), "utf8")).toBe(entry(was, QUESTION));
    const asked = on.runs().map(({ argv }) => argv);
    for (const path of FILES) {
      expect(asked.some((argv) => argv.includes(join(inContainer, path)))).toBe(true);
    }
  });

  test("forgotten with its chat, is deleted there, and the folder's other conversations stay",
    async () => {
      const dir = scratch();
      folderHere(dir);
      const on = server(() => NOTHING);
      const there = checkout(on, "fix-login");
      const inContainer = join(on.claudeHome, "projects", projectName(realpathSync(there)));
      writeConversation(inContainer, there);
      const other = "7e2f1d3b-46ca-4dad-9b1e-3c2d4e5f6071.jsonl";
      writeFileSync(join(inContainer, other), entry(there, QUESTION));
      const side = host(join(dir, "server"), on.places);
      const chat = { ...thread(), cwd: there, provider: "claude", sessionId: SESSION };
      side.store.commit(chat.id, { thread: chat });

      await side.moves.forget(there);

      expect(readdirSync(inContainer)).toStrictEqual([other]);
      expect(side.store.threadsIn(there)).toStrictEqual([]);
      const removed = [join(inContainer, FILES[0]), join(inContainer, SESSION)];
      expect(on.runs().some(({ argv }) => removed.every((path) => argv.includes(path)))).toBe(true);
    });
});
