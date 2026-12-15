import { existsSync, mkdirSync, readdirSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { create } from "@bufbuild/protobuf";
import { afterEach, describe, expect, jest, test } from "bun:test";

import { run } from "../src/daemon/daemon";
import { folder } from "../src/daemon/folder";
import { Delivery, WriteAttachmentRequestSchema } from "../src/gen/koyo/chat/v1/chat_pb";
import { HOST_VERSION } from "../src/protocol/build";
import { FakeProvider } from "../src/providers/fake";
import { wirePrompt } from "../src/rpc/convert/thread";
import { Store } from "../src/store/store";
import { prompt } from "./support/actor";
import { PLACES } from "./support/places";
import { CREATE } from "./support/records";
import { type Clients, next, overSocket, sent } from "./support/rpc";
import { removeScratch, scratch } from "./support/scratch";

afterEach(removeScratch);

/** The `koyo` a host is started with. */
const KOYO = "/Applications/Koyo.app/Contents/MacOS/koyo";

/**
 * A host of no providers in `root`, which a service manager keeps if `service`: what it comes to,
 * and word once it's ready.
 */
function bare(root: string, service: boolean): {
  outcome: ReturnType<typeof run>;
  ready: Promise<undefined>;
} {
  const ready = Promise.withResolvers<undefined>();
  const outcome = run({
    root,
    koyo: KOYO,
    foreground: true,
    service,
    followed: undefined,
    onHost: false,
    providers: [],
    places: PLACES,
    ready: () => {
      ready.resolve(undefined);
    },
  });
  return { outcome, ready: ready.promise };
}

/** A host serving `root`, a scratch folder unless given, once it said it's ready. */
async function started(provider = new FakeProvider(), root = scratch()): Promise<{
  root: string;
  outcome: Promise<unknown>;
  client: Clients;
}> {
  const ready = Promise.withResolvers<undefined>();
  const outcome = run({
    root,
    koyo: KOYO,
    foreground: true,
    service: false,
    followed: undefined,
    onHost: false,
    providers: [provider],
    places: PLACES,
    ready: () => {
      ready.resolve(undefined);
    },
  });
  await ready.promise;
  return { root, outcome, client: overSocket(folder(root).socket) };
}

test("writes its build beside its sockets, serves until asked to stop, then takes them away",
  async () => {
    const { root, outcome, client } = await started();
    const { socket, forwarded, version } = folder(root);
    expect(await Bun.file(version).text()).toStartWith(`daemon ${String(HOST_VERSION)}\n`);
    expect([existsSync(socket), existsSync(forwarded)]).toStrictEqual([true, true]);
    expect(await client.chats.shutdown({})).toMatchObject({});
    expect(await outcome).toBe("stopped");
    expect([socket, forwarded, version].map((path) => existsSync(path)))
      .toStrictEqual([false, false, false]);
  });

test("leaves its folder to the host that serves it", async () => {
  const { root, outcome, client } = await started();
  expect(await bare(root, false).outcome).toBe("another");
  await client.chats.shutdown({});
  await outcome;
});

test("stopping ends a live run as the host", async () => {
  const provider = new FakeProvider();
  const { root, outcome, client } = await started(provider);
  const created = await client.chats.createThread({ cwd: CREATE.cwd, provider: "fake" });
  const id = created.thread?.id ?? "";
  await client.chats.sendTurn({
    threadId: id,
    prompt: wirePrompt(prompt("Find it.")),
    delivery: Delivery.AUTO,
  });
  const { session } = provider;
  session.started();
  await client.chats.shutdown({});
  while (session.interrupts === 0) {
    await Bun.sleep(5);
  }
  session.finished("interrupted");
  await outcome;
  expect(session.killed).toBe(false);
  const store = Store.open(folder(root).database);
  const [thread] = store.threads();
  const stopped = thread === undefined ? [] : store.latest(thread.id, 1).runs;
  store.close();
  const byHost = { status: "interrupted", stop: { by: "host", force: false } };
  expect(stopped.at(0)).toMatchObject(byHost);
});

test("sweeps what no message names before it serves, and nothing a client sends up after",
  async () => {
    const root = scratch();
    const { attachments, socket } = folder(root);
    mkdirSync(attachments, { recursive: true });
    writeFileSync(join(attachments, "left-behind.png"), "");
    const ready = Promise.withResolvers<string[]>();
    const outcome = run({
      root,
      koyo: KOYO,
      foreground: true,
      service: false,
      followed: undefined,
      onHost: false,
      providers: [],
      places: PLACES,
      ready: () => {
        ready.resolve(readdirSync(attachments));
      },
    });
    expect(await ready.promise).toStrictEqual([]);
    const client = overSocket(socket);
    const end = { name: "shot.png", mime: "image/png" };
    const piece = sent(create(WriteAttachmentRequestSchema, { data: Buffer.from("png"), end }));
    const written = await client.chats.writeAttachment(piece);
    await client.chats.shutdown({});
    await outcome;
    expect(written.attachment).toMatchObject(end);
    expect(readdirSync(attachments)).toHaveLength(1);
  });

/**
 * How long after a host starts its gateway first keeps a file there, at the least: on macOS
 * Bun's watch tells nothing of a folder's first moments (`followFile`), in which no client has
 * asked the host anything.
 */
const FIRST_KEPT_MS = 250;

/**
 * How long after the gateway last kept a file a device leaves the pool, at the least: Bun's watch
 * on Linux leaves out word of a file like the word before it in the same millisecond
 * (`followFile`), and the gateway never removes a file as it keeps it.
 */
const LEAVING_MS = 20;

test("tells the clients that follow the threads each time what its processes are given of the "
  + "account in use becomes another, in the gateway's folder, there or not as it starts",
async () => {
  const root = join(scratch(), "agents");
  const { outcome, client } = await started(new FakeProvider(), root);
  const following = client.chats.followThreads({})[Symbol.asyncIterator]();
  expect((await next(following)).kind.case).toBe("threads");
  const { given } = folder(root);
  /** The gateway keeps `account` as the one in use, or none, through a new file and a rename. */
  const give = (account: string | null): void => {
    const vars = account === null ? {} : { CLAUDE_CODE_OAUTH_TOKEN: `token of ${account}` };
    writeFileSync(`${given}.new`, JSON.stringify({ vars, account }));
    renameSync(`${given}.new`, given);
  };
  const changed = async (): Promise<string | undefined> => {
    const { kind } = await next(following);
    return kind.case === "event" ? kind.value.kind.case : undefined;
  };

  await Bun.sleep(FIRST_KEPT_MS);
  give("ana@example.com");
  expect(await changed()).toBe("providersChanged");
  give("bo@example.com");
  expect(await changed()).toBe("providersChanged");
  give(null);
  expect(await changed()).toBe("providersChanged");
  await Bun.sleep(LEAVING_MS);
  rmSync(given);
  expect(await changed()).toBe("providersChanged");
  await following.return?.();
  await client.chats.shutdown({});
  await outcome;
});

/** Eleven minutes, a minute past the time a host with nothing to do gives itself. */
const ELEVEN_MINUTES_MS = 11 * 60_000;

/** Lets the steps the clock set off run. */
async function settle(): Promise<void> {
  for (let round = 0; round < 10; round += 1) {
    await Promise.resolve();
  }
}

describe("with nothing to do for eleven minutes", () => {
  afterEach(() => {
    jest.useRealTimers();
  });

  test("a host its starter started stops", async () => {
    jest.useFakeTimers();
    const root = scratch();
    const { outcome, ready } = bare(root, false);
    await ready;
    jest.advanceTimersByTime(ELEVEN_MINUTES_MS);
    expect(await outcome).toBe("stopped");
  });

  test("a host a service manager keeps serves on", async () => {
    jest.useFakeTimers();
    const root = scratch();
    const { outcome, ready } = bare(root, true);
    await ready;
    jest.advanceTimersByTime(ELEVEN_MINUTES_MS);
    await settle();
    expect(await Promise.race([outcome, Promise.resolve("serving")])).toBe("serving");
    jest.useRealTimers();
    await overSocket(folder(root).socket).chats.shutdown({});
    expect(await outcome).toBe("stopped");
  });
});
