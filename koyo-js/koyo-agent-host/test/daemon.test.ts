import { existsSync, mkdirSync, readdirSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { afterEach, describe, expect, jest, test } from "bun:test";

import { run } from "../src/daemon/daemon";
import { folder } from "../src/daemon/folder";
import { HANDSHAKE_LIMIT } from "../src/pipes/window";
import { FakeProvider } from "../src/providers/fake";
import { Store } from "../src/store/store";
import { prompt } from "./support/actor";
import { ignore } from "./support/handlers";
import { createdThread, LineClient, type Received } from "./support/line-client";
import { PLACES } from "./support/places";
import { CREATE } from "./support/records";
import { removeScratch, scratch } from "./support/scratch";

afterEach(removeScratch);

/** The `koyo` a host is started with. */
const KOYO = "/Applications/Koyo.app/Contents/MacOS/koyo";

/** A host of no providers in `root`, which a service manager keeps if `service`. */
async function bare(root: string, service: boolean): ReturnType<typeof run> {
  return await run({
    root,
    koyo: KOYO,
    foreground: true,
    service,
    followed: undefined,
    onHost: false,
    providers: [],
    places: PLACES,
    handshake: HANDSHAKE_LIMIT,
    ready: ignore,
  });
}

/** A host serving `root`, a scratch folder unless given, once it said it's ready. */
async function started(provider = new FakeProvider(), root = scratch()): Promise<{
  root: string;
  outcome: Promise<unknown>;
  client: LineClient;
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
    handshake: HANDSHAKE_LIMIT,
    ready: () => {
      ready.resolve(undefined);
    },
  });
  await ready.promise;
  const client = await LineClient.connect(folder(root).socket);
  await client.hello();
  return { root, outcome, client };
}

test("serves until asked to stop, then takes its socket away", async () => {
  const { root, outcome, client } = await started();
  client.request(1, "shutdown", {});
  expect(await client.next()).toMatchObject({ line: { id: 1, result: {} } });
  expect(await outcome).toBe("stopped");
  expect(existsSync(folder(root).socket)).toBe(false);
});

test("leaves its folder to the host that serves it", async () => {
  const { root, outcome, client } = await started();
  const another = bare(root, false);
  expect(await another).toBe("another");
  client.request(1, "shutdown", {});
  await outcome;
});

test("stopping ends a live run as the host", async () => {
  const provider = new FakeProvider();
  const { root, outcome, client } = await started(provider);
  client.request(1, "threads.create", CREATE);
  const { id } = createdThread(await client.next());
  client.request(2, "turns.send", { threadId: id, prompt: prompt("Find it."), delivery: "auto" });
  await client.next();
  const { session } = provider;
  session.started();
  client.request(3, "shutdown", {});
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
      handshake: HANDSHAKE_LIMIT,
      ready: () => {
        ready.resolve(readdirSync(attachments));
      },
    });
    expect(await ready.promise).toStrictEqual([]);
    const client = await LineClient.connect(socket);
    await client.hello();
    const end = { name: "shot.png", mime: "image/png" };
    const piece = { uploadId: crypto.randomUUID(), data: btoa("png"), end };
    client.request(1, "attachments.write", piece);
    const sent = await client.next();
    client.request(2, "shutdown", {});
    await outcome;
    expect(sent).toMatchObject({ line: { id: 1, result: { attachment: end } } });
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

test("tells the clients that watch threads each time what its processes are given of the "
  + "account in use becomes another, in the gateway's folder, there or not as it starts",
async () => {
  const root = join(scratch(), "agents");
  const { outcome, client } = await started(new FakeProvider(), root);
  client.request(1, "threads.watch", {});
  expect(await client.next()).toMatchObject({ line: { id: 1, result: [] } });
  const { given } = folder(root);
  /** The gateway keeps `account` as the one in use, or none, through a new file and a rename. */
  const give = (account: string | null): void => {
    const vars = account === null ? {} : { CLAUDE_CODE_OAUTH_TOKEN: `token of ${account}` };
    writeFileSync(`${given}.new`, JSON.stringify({ vars, account }));
    renameSync(`${given}.new`, given);
  };
  const changed: Received = {
    kind: "line",
    line: { event: "providers.changed", params: {} },
  };

  await Bun.sleep(FIRST_KEPT_MS);
  give("ana@example.com");
  expect(await client.next()).toStrictEqual(changed);
  give("bo@example.com");
  expect(await client.next()).toStrictEqual(changed);
  give(null);
  expect(await client.next()).toStrictEqual(changed);
  await Bun.sleep(LEAVING_MS);
  rmSync(given);
  expect(await client.next()).toStrictEqual(changed);
  client.request(2, "shutdown", {});
  expect(await client.next()).toMatchObject({ line: { id: 2, result: {} } });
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
    const outcome = bare(root, false);
    jest.advanceTimersByTime(ELEVEN_MINUTES_MS);
    expect(await outcome).toBe("stopped");
  });

  test("a host a service manager keeps serves on", async () => {
    jest.useFakeTimers();
    const root = scratch();
    const outcome = bare(root, true);
    jest.advanceTimersByTime(ELEVEN_MINUTES_MS);
    await settle();
    expect(await Promise.race([outcome, Promise.resolve("serving")])).toBe("serving");
    jest.useRealTimers();
    const client = await LineClient.connect(folder(root).socket);
    await client.hello();
    client.request(1, "shutdown", {});
    expect(await client.next()).toMatchObject({ line: { id: 1, result: {} } });
    expect(await outcome).toBe("stopped");
  });
});
