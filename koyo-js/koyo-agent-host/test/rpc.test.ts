import { join } from "node:path";

import { create, fromBinary, toBinary } from "@bufbuild/protobuf";
import { Code, ConnectError } from "@connectrpc/connect";
import { afterEach, describe, expect, test } from "bun:test";

import { HealthCheckResponse_ServingStatus } from "../src/gen/grpc/health/v1/health_pb";
import {
  ClientKind,
  CreateThreadRequestSchema,
  type WriteAttachmentRequest,
  WriteAttachmentRequestSchema,
} from "../src/gen/koyo/chat/v1/chat_pb";
import {
  Failure_Code,
  FailureSchema,
  ItemSchema,
  RequestSchema,
  ResponseSchema,
  ThreadSchema,
} from "../src/gen/koyo/chat/v1/records_pb";
import { CliChatId, ItemId, MessageId, newId, RequestId, RunId } from "../src/protocol/ids";
import type { Item, Request, Response } from "../src/protocol/model";
import { CALLER_HEADER } from "../src/rpc/caller";
import { readItem, wireItem } from "../src/rpc/convert/items";
import { readRequest, readResponse, wireRequest, wireResponse } from "../src/rpc/convert/requests";
import { readThread, wireThread } from "../src/rpc/convert/thread";
import { READ_MAX_BYTES, type RpcServer, serveRpc } from "../src/rpc/server";
import { assemble, type Assembled, stopAssembled } from "./support/host";
import { CREATE, thread as record } from "./support/records";
import { type Clients, inProcess, next, overSocket, sent, session } from "./support/rpc";
import { removeScratch } from "./support/scratch";
import { until } from "./support/wait";

const servers: RpcServer[] = [];
afterEach(async () => {
  await Promise.all(servers.splice(0).map(async (server) => {
    await server.stop();
  }));
  stopAssembled();
  removeScratch();
});

/** A device of the pool, as the gateway names it. */
const DEVICE = { [CALLER_HEADER]: `device ${"ab".repeat(32)}` };

/** The host `on` serves on a socket of origin `origin`, reached over it. */
async function overASocket(on: Assembled, origin: "here" | "forwarded"): Promise<Clients> {
  const path = origin === "here" ? on.dir.socket : on.dir.forwarded;
  servers.push(await serveRpc(path, origin, on.served));
  return overSocket(path);
}

/** How the call `asked` was refused: its code, and its `Failure`'s code if it says one. */
async function refusal(asked: Promise<unknown>): Promise<[Code, number | undefined]> {
  try {
    await asked;
  } catch (error) {
    const refused = ConnectError.from(error);
    return [refused.code, refused.findDetails(FailureSchema).at(0)?.code];
  }
  throw new Error("The call was answered.");
}

/** A file's one piece of `size` bytes, its last. */
function onePiece(size: number): AsyncIterable<WriteAttachmentRequest> {
  return sent(create(WriteAttachmentRequestSchema, {
    data: new Uint8Array(size),
    end: { name: "big.bin", mime: "application/octet-stream" },
  }));
}

describe("each service's convert", () => {
  test("a chat goes over the wire and comes back the same", () => {
    const chat = { ...record(), progress: null };
    expect(readThread(fromBinary(ThreadSchema, toBinary(ThreadSchema, wireThread(chat)))))
      .toStrictEqual(chat);
  });

  test("a row of each kind goes over the wire and comes back the same", () => {
    const base = {
      id: newId(ItemId),
      threadId: record().id,
      runId: newId(RunId),
      ordinal: 3,
      status: "completed" as const,
      seq: 7,
      at: "2026-11-03T18:00:00.000Z",
    };
    const items: Item[] = [
      {
        ...base,
        kind: "user_message",
        payload: { messageId: newId(MessageId), text: "Hi.", attachments: [], delivered: "turn" },
      },
      { ...base, kind: "assistant_text", payload: { text: "Hello." } },
      {
        ...base,
        kind: "tool",
        payload: {
          name: "Bash",
          family: "command",
          label: "ls",
          input: { command: "ls", flags: ["-l"], depth: 2, quiet: null },
          output: null,
          exitCode: 0,
          patch: [{ oldStart: 1, oldLines: 1, newStart: 1, newLines: 2, lines: ["-a", "+b"] }],
          files: [],
          server: null,
          images: [{ file: "a.png", name: "shot.png", mime: "image/png" }],
        },
      },
      { ...base, kind: "compaction", payload: { trigger: "auto", before: 900, after: null } },
      { ...base, kind: "notice", payload: { level: "warning", text: "Careful." } },
    ];
    for (const item of items) {
      expect(readItem(fromBinary(ItemSchema, toBinary(ItemSchema, wireItem(item)))))
        .toStrictEqual(item);
    }
  });

  test("a request and its answer go over the wire and come back the same", () => {
    const request: Request = {
      id: newId(RequestId),
      threadId: record().id,
      runId: newId(RunId),
      status: "answered",
      payload: {
        kind: "question",
        questions: [{
          id: "q1",
          header: "Which",
          question: "Which test?",
          multiSelect: false,
          options: [{ label: "ledger", description: null, preview: "a" }],
        }],
        live: true,
      },
      answer: { kind: "question", answers: { q1: ["ledger"] } },
      createdAt: "2026-12-15T09:30:00.000Z",
      resolvedAt: null,
      seq: 4,
    };
    expect(readRequest(fromBinary(RequestSchema, toBinary(RequestSchema, wireRequest(request)))))
      .toStrictEqual(request);
    const response: Response = { kind: "approval", decision: "allow_session", message: null };
    const bytes = toBinary(ResponseSchema, wireResponse(response));
    expect(readResponse(fromBinary(ResponseSchema, bytes))).toStrictEqual(response);
  });

  test("a value of a newer client's that the host doesn't know is a bad request", async () => {
    const app = inProcess(assemble().served);
    const permission99 = Uint8Array.of(0x30, 0x63);
    const asked = app.chats.createThread(fromBinary(CreateThreadRequestSchema, permission99));
    expect(await refusal(asked)).toStrictEqual([Code.InvalidArgument, Failure_Code.BAD_REQUEST]);
  });
});

describe("the forwarded caller rule", () => {
  test("a call on the forwarded socket that names no caller is refused UNAUTHENTICATED; one that "
    + "names a device is served", async () => {
    const on = assemble();
    for (const app of [inProcess(on.served, "forwarded"), await overASocket(on, "forwarded")]) {
      expect(await refusal(app.chats.getHostStatus({})))
        .toStrictEqual([Code.Unauthenticated, undefined]);
      expect((await app.chats.getHostStatus({}, { headers: DEVICE })).busy).toBe(false);
    }
  });

  test("a container may report its own CLI chats alone, and call nothing else", async () => {
    const on = assemble();
    const app = inProcess(on.served, "forwarded");
    const container = { [CALLER_HEADER]: "container cl-w4-01" };
    expect(await refusal(app.chats.getHostStatus({}, { headers: container })))
      .toStrictEqual([Code.PermissionDenied, Failure_Code.NOT_ALLOWED]);
    const report = { provider: "fake", chat: newId(CliChatId), event: "idle" };
    on.store.addCliChat(CliChatId.parse(report.chat), "fake", "/work/cl-w4-02/repo");
    expect(await refusal(app.cli.reportCliChat(report, { headers: container })))
      .toStrictEqual([Code.PermissionDenied, Failure_Code.NOT_ALLOWED]);
    expect(await app.cli.reportCliChat(report, { headers: DEVICE })).toMatchObject({ output: "" });
  });

  test("a session is its caller's alone", async () => {
    const on = assemble();
    const app = inProcess(on.served, "forwarded");
    const kept = await session(inProcess(on.served));
    const named = { ...DEVICE, ...kept.header };
    expect((await refusal(app.chats.getHostStatus({}, { headers: named })))[0])
      .toBe(Code.FailedPrecondition);
    kept.close();
  });
});

describe("a message past the bound", () => {
  test("is refused RESOURCE_EXHAUSTED, in this process and over the socket", async () => {
    const on = assemble();
    for (const app of [inProcess(on.served), await overASocket(on, "here")]) {
      const written = app.chats.writeAttachment(onePiece(READ_MAX_BYTES + 1));
      expect((await refusal(written))[0]).toBe(Code.ResourceExhausted);
      const fits = await app.chats.writeAttachment(onePiece(READ_MAX_BYTES / 2));
      expect(fits.attachment?.name).toBe("big.bin");
    }
  });
});

describe("a stream's end", () => {
  test("reaches its handler as the client cancels: the window it was shows the chat no more",
    async () => {
      const on = assemble();
      const app = await overASocket(on, "here");
      const thread = on.host.threads.create(CREATE);
      const window = await session(app, ClientKind.APP);
      const ending = new AbortController();
      const opened = app.chats.openThread({ threadId: thread.id }, {
        headers: window.header,
        signal: ending.signal,
      })[Symbol.asyncIterator]();
      await opened.next();
      expect(on.host.showing.acting({ chat: thread.id })?.id).toBe(window.id);
      ending.abort();
      await opened.next().catch(() => null);
      expect(await until(() => on.host.showing.acting({ chat: thread.id }) === undefined, 1_000))
        .toBe(true);
      window.close();
    });

  test("reaches its handler as its deadline passes: the session it was ends", async () => {
    const on = assemble();
    for (const app of [inProcess(on.served), await overASocket(on, "here")]) {
      const opened = app.chats.openSession({ kind: ClientKind.TEST }, { timeoutMs: 100 });
      const reading = opened[Symbol.asyncIterator]();
      expect((await next(reading)).kind.case).toBe("welcome");
      expect(on.served.sessions.others(undefined)).toBe(1);
      expect((await refusal(reading.next()))[0]).toBe(Code.DeadlineExceeded);
      expect(await until(() => on.served.sessions.others(undefined) === 0, 1_000)).toBe(true);
    }
  });
});

describe("the windows of Koyo's app", () => {
  test("a CLI chat's: opening it acts unless it resumes, closing it takes the window out, and "
    + "only the app's sessions say so", async () => {
    const on = assemble();
    const app = inProcess(on.served);
    const chat = newId(CliChatId);
    const shown = { cliChat: chat };
    const first = await session(app, ClientKind.APP);
    const second = await session(app, ClientKind.APP);
    const tested = await session(app, ClientKind.TEST);
    await app.cli.openCliChat({ chat, resume: true }, { headers: first.header });
    await app.cli.openCliChat({ chat, resume: true }, { headers: second.header });
    expect(on.host.showing.acting(shown)?.id).toBe(first.id);
    await app.cli.openCliChat({ chat, resume: false }, { headers: second.header });
    expect(on.host.showing.acting(shown)?.id).toBe(second.id);
    expect(await refusal(app.cli.openCliChat({ chat, resume: false }, { headers: tested.header })))
      .toStrictEqual([Code.PermissionDenied, Failure_Code.NOT_ALLOWED]);
    await app.cli.closeCliChat({ chat }, { headers: second.header });
    expect(on.host.showing.acting(shown)?.id).toBe(first.id);
    for (const kept of [first, second, tested]) {
      kept.close();
    }
  });
});

describe("over a real socket", () => {
  test("counts another session as busy: two builds don't take turns stopping it", async () => {
    const chats = assemble();
    const app = await overASocket(chats, "here");
    const first = await session(app);
    expect((await app.chats.getHostStatus({}, { headers: first.header })).busy).toBe(false);
    const second = await session(app);
    expect((await app.chats.getHostStatus({}, { headers: first.header })).busy).toBe(true);
    second.close();
    expect(await until(() => chats.served.sessions.others(undefined) === 1, 1_000)).toBe(true);
    expect((await app.chats.getHostStatus({}, { headers: first.header })).busy).toBe(false);
    first.close();
  });

  test("the host answers its health, follows its chats and opens one", async () => {
    const on = assemble();
    const app = await overASocket(on, "here");
    expect((await app.health.check({})).status).toBe(HealthCheckResponse_ServingStatus.SERVING);
    const following = app.chats.followThreads({})[Symbol.asyncIterator]();
    expect((await next(following)).kind.case).toBe("threads");
    const { thread } = await app.chats.createThread({ cwd: CREATE.cwd, provider: "fake" });
    expect((await next(following)).kind).toMatchObject({
      case: "event",
      value: { kind: { case: "summary", value: { id: thread?.id } } },
    });
    const opened = app.chats.openThread({ threadId: thread?.id ?? "" })[Symbol.asyncIterator]();
    expect((await next(opened)).kind).toMatchObject({
      case: "snapshot",
      value: { thread: { id: thread?.id } },
    });
    await app.chats.updateThread({ threadId: thread?.id ?? "", title: "Flaky ledger" });
    expect((await next(opened)).kind).toMatchObject({
      case: "changed",
      value: { thread: { title: "Flaky ledger" } },
    });
    await opened.return?.();
    await following.return?.();
    expect(join(on.dir.root, "host.sock")).toBe(on.dir.socket);
  });
});
