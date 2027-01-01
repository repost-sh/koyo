import { readdirSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

import { create } from "@bufbuild/protobuf";
import { Code, ConnectError } from "@connectrpc/connect";
import { afterEach, describe, expect, test } from "bun:test";

import {
  ClientKind,
  Delivery,
  type FollowThreadsResponse,
  type OpenThreadResponse,
  Rendition,
  WriteAttachmentRequestSchema,
} from "../src/gen/koyo/chat/v1/chat_pb";
import { Brief, Mode } from "../src/gen/koyo/chat/v1/records_pb";
import { newId, RunId, ThreadId } from "../src/protocol/ids";
import type { Attachment, Thread } from "../src/protocol/model";
import { FakeProvider } from "../src/providers/fake";
import { answer } from "../src/providers/fake-answer";
import { DRAW_PICTURE, PICTURES, SHOW_PICTURES } from "../src/providers/fake-pictures";
import { GeminiCliProvider } from "../src/providers/gemini/provider";
import { OpencodeProvider } from "../src/providers/opencode/provider";
import { wirePrompt } from "../src/rpc/convert/thread";
import { prompt } from "./support/actor";
import { running } from "./support/chat";
import { nowhere } from "./support/harness";
import { assemble, KOYO, stopAssembled } from "./support/host";
import { PLACES } from "./support/places";
import { turnOf } from "./support/provider";
import { CREATE } from "./support/records";
import { type Clients, inProcess, next, sent, session } from "./support/rpc";
import { removeScratch } from "./support/scratch";
import { settle, until as eventually } from "./support/wait";

afterEach(() => {
  stopAssembled();
  removeScratch();
});

/** `CREATE` as the wire asks it. */
const CREATING = { cwd: CREATE.cwd, provider: "fake", fast: false, plan: false };

/** The code a refusal of `call` came with, and its message. */
async function refusal(call: Promise<unknown>): Promise<[Code, string]> {
  try {
    await call;
  } catch (error) {
    const refused = ConnectError.from(error);
    return [refused.code, refused.rawMessage];
  }
  throw new Error("The call was answered.");
}

/** The chat a `CreateThread` answer carries. */
async function made(clients: Clients, asked = {}): Promise<{ id: string; tabOpen: boolean }> {
  const { thread } = await clients.chats.createThread({ ...CREATING, ...asked });
  if (thread === undefined) {
    throw new Error("No chat was made.");
  }
  return thread;
}

describe("the host", () => {
  test("hands the person's preferences to its providers, on what the machine runs, and answers "
    + "the catalog with them", async () => {
    const chats = assemble();
    const machine = { cli: { fake: { arguments: ["--verbose"] } } };
    writeFileSync(chats.dir.machine, JSON.stringify(machine));
    const app = inProcess(chats.served);
    await app.chats.reloadMachine({});
    const catalog = { provider: "fake", cwd: chats.dir.root };
    chats.provider.settingsMode = "accept_edits";
    expect((await app.chats.getCatalog(catalog)).catalog?.defaultMode).toBe(Mode.ACCEPT_EDITS);
    const preferences = {
      defaultMode: Mode.AUTO,
      koyoTools: true,
      progress: true,
      instructions: true,
    };
    await app.chats.setPreferences({ preferences });
    expect(chats.provider.config).toStrictEqual({
      antigravityProfile: null,
      antigravitySandbox: false,
      defaultMode: "auto",
      koyoTools: KOYO,
      progress: true,
      instructions: true,
      cli: {
        fake: { model: null, effort: null, mode: null, arguments: ["--verbose"], environment: {} },
      },
    });
    expect((await app.chats.getCatalog(catalog)).catalog?.defaultMode).toBe(Mode.AUTO);
  });

  test("opens a chat that names no mode in Koyo's default, with Koyo's tools and the progress tool",
    async () => {
      const chats = assemble();
      const app = inProcess(chats.served);
      const preferences = { defaultMode: Mode.ACCEPT_EDITS, koyoTools: true, progress: true };
      await app.chats.setPreferences({ preferences });
      const thread = chats.host.threads.create(CREATE);
      chats.host.threads.actor(thread.id).send(prompt("Find the flaky test."), "auto");
      expect(chats.provider.session.spec).toMatchObject({
        threadId: thread.id,
        permission: "accept_edits",
        koyoTools: { command: KOYO, args: ["mcp"] },
        progress: true,
        brief: null,
      });
    });

  test("pushes a changed defaultMode to live sessions that inherit it, never explicit ones",
    async () => {
      const chats = assemble();
      const app = inProcess(chats.served);
      const inherited = chats.host.threads.create(CREATE);
      chats.host.threads.actor(inherited.id).send(prompt("First."), "auto");
      const inheritedSession = chats.provider.session;
      const explicit = chats.host.threads.create({ ...CREATE, permission: "ask" });
      chats.host.threads.actor(explicit.id).send(prompt("Second."), "auto");
      const explicitSession = chats.provider.session;

      await app.chats.setPreferences({ preferences: { defaultMode: Mode.FULL_ACCESS } });
      expect(inheritedSession.changes).toStrictEqual([{ permission: "full_access" }]);
      expect(explicitSession.changes).toStrictEqual([]);
    });

  test("keeps the brief a chat is created with, which its summary carries", async () => {
    const chats = assemble();
    const app = inProcess(chats.served);
    const { thread } = await app.chats.createThread({ ...CREATING, brief: Brief.ENVIRONMENT });
    expect(thread?.brief).toBe(Brief.ENVIRONMENT);
    expect(chats.store.threads().map(({ brief }) => brief)).toStrictEqual(["environment"]);
    const following = app.chats.followThreads({})[Symbol.asyncIterator]();
    expect(await next(following)).toMatchObject({
      kind: { case: "threads", value: { summaries: [{ brief: Brief.ENVIRONMENT }] } },
    });
    await following.return?.();
  });

  test("refuses a brief on a provider that can't tell its agent one, and makes no chat",
    async () => {
      const gemini = new GeminiCliProvider({ onHost: false, harness: nowhere, places: PLACES });
      const chats = assemble([gemini]);
      const app = inProcess(chats.served);
      const asked = { ...CREATING, provider: "gemini", brief: Brief.ENVIRONMENT };
      const message = "`gemini` can't tell its agent what a chat was created to do, so it can't "
        + "take a chat with a brief.";
      expect(await refusal(app.chats.createThread(asked)))
        .toStrictEqual([Code.FailedPrecondition, message]);
      expect(chats.store.threads()).toStrictEqual([]);
    });

  test("leaves Koyo's tools and the progress tool off while the preferences don't name them",
    async () => {
      const chats = assemble();
      const app = inProcess(chats.served);
      await app.chats.setPreferences({ preferences: {} });
      const thread = chats.host.threads.create(CREATE);
      chats.host.threads.actor(thread.id).send(prompt("Find the flaky test."), "auto");
      expect(chats.provider.session.spec).toMatchObject({ koyoTools: null, progress: false });
    });

  test("follows the chats: those now first, then each change in step order, each counted before "
    + "the answer that made it", async () => {
    const chats = assemble();
    const app = inProcess(chats.served);
    const kept = await session(app, ClientKind.APP);
    const following = app.chats.followThreads({}, { headers: kept.header })[Symbol.asyncIterator]();
    expect(await next(following))
      .toMatchObject({ kind: { case: "threads", value: { summaries: [] } } });
    const { told } = await app.chats.createThread(CREATING, { headers: kept.header });
    expect(told).toBe(1n);
    const created: FollowThreadsResponse = await next(following);
    expect(created)
      .toMatchObject({ kind: { case: "event", value: { kind: { case: "summary" } } } });
    await following.return?.();
    kept.close();
  });

  test("opens a chat: its snapshot, then each change, in step order", async () => {
    const chats = assemble();
    const app = inProcess(chats.served);
    const thread = await made(app);
    const opened = app.chats.openThread({ threadId: thread.id })[Symbol.asyncIterator]();
    expect(await next(opened)).toMatchObject({
      kind: { case: "snapshot", value: { thread: { id: thread.id }, rows: { runs: [] } } },
    });
    await app.chats.sendTurn({
      threadId: thread.id,
      prompt: wirePrompt(prompt("Find the flaky test.")),
      delivery: Delivery.AUTO,
    });
    const told: OpenThreadResponse["kind"]["case"][] = [(await next(opened)).kind.case];
    chats.provider.session.started();
    chats.provider.session.startsText("m1:0");
    chats.provider.session.report({ type: "item.appended", key: "m1:0", text: "Found it." });
    for (let count = 0; count < 3; count += 1) {
      told.push((await next(opened)).kind.case);
    }
    expect(told).toStrictEqual(["changed", "changed", "changed", "appended"]);
    await opened.return?.();
  });

  test("refuses an attachment outside its folder", async () => {
    const chats = assemble();
    const app = inProcess(chats.served);
    const thread = chats.host.threads.create(CREATE);
    writeFileSync(join(chats.dir.root, "secret"), "");
    symlinkSync(join(chats.dir.root, "secret"), join(chats.dir.attachments, "link.png"));
    for (const file of ["../secret", "link.png", "missing.png"]) {
      const looking = app.chats.sendTurn({
        threadId: thread.id,
        prompt: wirePrompt({
          ...prompt("Look."),
          attachments: [{ file, name: file, mime: "image/png" }],
        }),
        delivery: Delivery.AUTO,
      });
      expect((await refusal(looking))[0]).toBe(Code.InvalidArgument);
    }
  });

  test("refuses a message with neither words nor files", async () => {
    const chats = assemble();
    const app = inProcess(chats.served);
    const thread = chats.host.threads.create(CREATE);
    const blank = app.chats.sendTurn({
      threadId: thread.id,
      prompt: wirePrompt(prompt(" \n")),
      delivery: Delivery.AUTO,
    });
    expect((await refusal(blank))[0]).toBe(Code.InvalidArgument);
    const edited = app.chats.editQueued({ threadId: thread.id, runId: newId(RunId), text: "" });
    expect((await refusal(edited))[0]).toBe(Code.InvalidArgument);
  });

  test("is told which chats have a tab, and lists it with them", async () => {
    const chats = assemble();
    const app = inProcess(chats.served);
    const thread = await made(app, { cwd: chats.dir.root });
    expect(thread.tabOpen).toBe(true);
    await app.chats.setThreadTab({ threadId: thread.id, open: false });
    const following = app.chats.followThreads({})[Symbol.asyncIterator]();
    expect(await next(following)).toMatchObject({
      kind: { case: "threads", value: { summaries: [{ id: thread.id, tabOpen: false }] } },
    });
    await following.return?.();
  });

  test("takes a tab's coming and going as no work, and what already holds as nothing", async () => {
    const chats = assemble();
    const app = inProcess(chats.served);
    const id = ThreadId.parse((await made(app, { cwd: chats.dir.root })).id);
    const thread = chats.host.threads.actor(id).thread;
    const now = (): Thread => chats.host.threads.actor(id).thread;
    await app.chats.setThreadTab({ threadId: id, open: true });
    expect(now().seq).toBe(thread.seq);
    await app.chats.setThreadTab({ threadId: id, open: false });
    expect(now()).toMatchObject({ tabOpen: false, updatedAt: thread.updatedAt });
    expect(now().seq).not.toBe(thread.seq);
  });

  test("answers a tab's closing at once, while the chat it stops takes its time", async () => {
    const chats = assemble();
    const app = inProcess(chats.served);
    const thread = chats.host.threads.create(CREATE);
    await running({ ...chats, threads: chats.host.threads, thread });
    await app.chats.setThreadTab({ threadId: thread.id, open: false });
    expect(chats.store.latest(thread.id, 1).runs.at(0)?.status).toBe("stopping");
    const { session: live } = chats.provider;
    live.finished("interrupted");
    expect(await eventually(() => live.closed, 1_000)).toBe(true);
  });

  test("puts a chat that names no provider on its first", async () => {
    const chats = assemble();
    const app = inProcess(chats.served);
    const { thread } = await app.chats.createThread({ cwd: chats.dir.root });
    expect(thread?.provider).toBe("fake");
    expect((await app.chats.getCatalog({ cwd: chats.dir.root })).catalog).toBeDefined();
  });

  test("says a thread it doesn't have isn't there", async () => {
    const chats = assemble();
    const app = inProcess(chats.served);
    const opened = app.chats.openThread({ threadId: "0193a2f0-6c1e-7b3a-9f21-4d5e6f708192" });
    expect((await refusal(opened[Symbol.asyncIterator]().next()))[0]).toBe(Code.NotFound);
  });

  test("routes status, catalog and threads across multiple providers", async () => {
    const agy = new FakeProvider({
      id: "antigravity",
      name: "Google Antigravity",
      capabilities: { plan: false, compact: false, rewind: false },
      clientMintsSessionId: false,
    });
    agy.settingsModel = "gemini-4-neon";
    const chats = assemble([agy]);
    const app = inProcess(chats.served);
    expect(await app.chats.listProviders({ refresh: false })).toMatchObject({
      providers: [
        {
          provider: "fake",
          name: "Fake",
          chatView: { capabilities: { plan: true, rewind: true } },
        },
        {
          provider: "antigravity",
          name: "Google Antigravity",
          chatView: { capabilities: { plan: false, compact: false, rewind: false } },
        },
      ],
    });
    const catalog = await app.chats.getCatalog({ provider: "antigravity", cwd: chats.dir.root });
    expect(catalog.catalog?.defaultModel).toBe("gemini-4-neon");
    const thread = await made(app, { cwd: chats.dir.root, provider: "antigravity" });
    await app.chats.sendTurn({
      threadId: thread.id,
      prompt: wirePrompt(prompt("Hello Gemini.")),
      delivery: Delivery.AUTO,
    });
    expect(agy.session.spec.sessionId).toBeNull();
    expect(chats.provider.sessions).toHaveLength(0);
  });
});

describe("a provider's status", () => {
  test("on a host offers no command to install or sign in, as Koyo puts each harness there",
    async () => {
      const opencode = new OpencodeProvider({
        environment: async () => await Promise.resolve({}),
        onHost: true,
        harness: nowhere,
      });
      const app = inProcess(assemble([opencode], true).served);
      const { providers } = await app.chats.listProviders({ refresh: false });
      expect(providers.map(({ provider, installCommand, signInCommand }) => ({
        provider,
        installCommand,
        signInCommand,
      }))).toStrictEqual([
        { provider: "fake", installCommand: undefined, signInCommand: undefined },
        { provider: "opencode", installCommand: undefined, signInCommand: undefined },
      ]);
    });
});

describe("attachments", () => {
  test("go up in pieces, named once the last comes, and come back the same", async () => {
    const chats = assemble();
    const app = inProcess(chats.served);
    const bytes = Buffer.from("a picture, whole");
    const pieces = sent(
      create(WriteAttachmentRequestSchema, { data: bytes.subarray(0, 5) }),
      create(WriteAttachmentRequestSchema, {
        data: bytes.subarray(5),
        end: { name: "picture.png", mime: "image/png" },
      }),
    );
    const { attachment } = await app.chats.writeAttachment(pieces);
    expect(attachment?.name).toBe("picture.png");
    const read: Uint8Array[] = [];
    for await (const { data } of app.chats.readAttachment({ file: attachment?.file ?? "" })) {
      read.push(data);
    }
    expect(Buffer.concat(read)).toStrictEqual(bytes);
  });

  test("an unfinished one goes with its stream", async () => {
    const chats = assemble();
    const app = inProcess(chats.served);
    const data = Buffer.from("half a picture,");
    const half = sent(create(WriteAttachmentRequestSchema, { data }));
    expect((await refusal(app.chats.writeAttachment(half)))[0]).toBe(Code.InvalidArgument);
    expect(readdirSync(chats.dir.uploads)).toStrictEqual([]);
  });
});

describe("a picture a tool gave back", () => {
  test("is kept with its row under what the tool read, reads back whole, and goes with the chat",
    async () => {
      const chats = assemble();
      const app = inProcess(chats.served);
      const thread = chats.host.threads.create(CREATE);
      chats.host.threads.actor(thread.id).send(prompt(SHOW_PICTURES), "auto");
      answer(chats.provider.session, turnOf(SHOW_PICTURES));
      await settle();
      const { items } = chats.store.latest(thread.id, 1);
      const images = items.flatMap((item) => item.kind === "tool" ? item.payload.images : []);
      expect(images.map(({ name, mime }) => [name, mime])).toStrictEqual(
        PICTURES.map(({ file, picture }) => [file, picture.mime]),
      );
      for (const [index, { file }] of images.entries()) {
        const read: Uint8Array[] = [];
        for await (const { data } of app.chats.readAttachment({ file })) {
          read.push(data);
        }
        expect(Buffer.concat(read).toString("base64")).toBe(PICTURES[index]?.picture.data ?? "");
      }

      const listed = await app.chats.listThreadPictures({ threadId: thread.id });
      expect(listed.pictures.map(({ file }) => file)).toStrictEqual(
        images.map(({ file }) => file),
      );
      const file = images[2]?.file ?? "";
      const screen: Uint8Array[] = [];
      const asked = { file, rendition: Rendition.SCREEN };
      for await (const { data } of app.chats.readAttachment(asked)) {
        screen.push(data);
      }
      const drawn = { width: 240, height: 480, format: "webp" };
      expect(await new Bun.Image(Buffer.concat(screen)).metadata()).toMatchObject(drawn);
      const small = [];
      const files = [file, "gone.png", images[0]?.file ?? ""];
      for await (const one of app.chats.readThumbnails({ files })) {
        small.push(one);
      }
      expect(small.map((one) => one.file)).toStrictEqual([file, images[0]?.file ?? ""]);
      expect(await new Bun.Image(small[0]?.data ?? new Uint8Array()).metadata())
        .toMatchObject(drawn);
      expect(readdirSync(chats.dir.copies)).toHaveLength(4);

      await app.chats.deleteThread({ threadId: thread.id });
      expect(readdirSync(chats.dir.attachments)).toStrictEqual([]);
      expect(readdirSync(chats.dir.copies)).toStrictEqual([]);
    });
});

describe("a picture an answer shows", () => {
  test("is kept with the answer as it's whole, and stays once its file is gone", async () => {
    const chats = assemble();
    const app = inProcess(chats.served);
    const thread = chats.host.threads.create(CREATE);
    chats.host.threads.actor(thread.id).send(prompt(DRAW_PICTURE), "auto");
    answer(chats.provider.session, turnOf(DRAW_PICTURE));
    const kept = (): Attachment[] => {
      return chats.store.latest(thread.id, 1).items.flatMap((item) => {
        return item.kind === "assistant_text" ? item.payload.images ?? [] : [];
      });
    };
    expect(await eventually(() => kept().length > 0, 5_000)).toBe(true);
    const [picture] = kept();
    expect(kept()).toHaveLength(1);
    expect(picture).toMatchObject({ name: PICTURES[0]?.file, mime: "image/png" });
    rmSync(dirname(picture?.sources?.[0] ?? ""), { recursive: true });

    const { pictures } = await app.chats.listThreadPictures({ threadId: thread.id });
    expect(pictures).toHaveLength(1);
    expect(pictures[0]).toMatchObject({ file: picture?.file, sources: picture?.sources });
    expect(readdirSync(chats.dir.attachments)).toStrictEqual([picture?.file ?? ""]);
  });
});

describe("a move's hold", () => {
  test("of a worktree's chats is the move's: it outlasts its stream, and ends with the move's "
    + "release", async () => {
    const chats = assemble();
    const thread = chats.host.threads.create(CREATE);
    const service = inProcess(chats.served);
    const hold = { cwd: CREATE.cwd, move: "01a2525e-7a10-7c3e-9d1f-6b2a3c4d5e6f" };
    const said = [];
    for await (const { kind } of service.moves.holdFolder(hold)) {
      said.push(kind);
    }
    expect(said).toStrictEqual([{ case: "held", value: true }]);
    const again = [];
    for await (const { kind } of service.moves.holdFolder(hold)) {
      again.push(kind);
    }
    expect(again).toStrictEqual([{ case: "held", value: true }]);
    const actor = chats.host.threads.actor(thread.id);
    expect(() => actor.send(prompt("Go on."), "auto")).toThrow("moving");
    await service.moves.releaseHold({ move: hold.move });
    expect(actor.send(prompt("Go on."), "auto").delivered).toBe("started");
  });
});
