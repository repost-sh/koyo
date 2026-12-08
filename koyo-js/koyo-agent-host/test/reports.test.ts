import { existsSync, mkdirSync, readdirSync } from "node:fs";
import { join } from "node:path";

import { afterEach, expect, test } from "bun:test";

import { run } from "../src/daemon/daemon";
import { type Folder, folder } from "../src/daemon/folder";
import { CliChatId } from "../src/protocol/ids";
import { FakeProvider } from "../src/providers/fake";
import { NOTHING } from "../src/providers/shared/given";
import { Store } from "../src/store/store";
import { LineClient } from "./support/line-client";
import { removeScratch, scratch } from "./support/scratch";
import { checkout, type Server, server } from "./support/server";

const KOYO = "/Applications/Koyo.app/Contents/MacOS/koyo";
const OURS = "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a11";
const THEIRS = "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a12";
const HERE = "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a13";
const REFUSED = { error: { code: "not_allowed" } };

const clients: LineClient[] = [];
afterEach(() => {
  for (const client of clients.splice(0)) {
    client.close();
  }
  removeScratch();
});

/** The host's folder in `on`'s data folder. */
function folderOf(on: Server): Folder {
  return folder(join(on.data, "agents"));
}

/** The socket container `name`'s CLI chats report on. */
function socketOf(on: Server, name: string): string {
  return join(folderOf(on).containers, `${name}.sock`);
}

interface Running {
  readonly outcome: Promise<unknown>;
  readonly app: LineClient;
}

/** The host of `on`'s data folder, once it said it's ready, and a client of its own socket. */
async function started(on: Server): Promise<Running> {
  const ready = Promise.withResolvers<undefined>();
  const outcome = run({
    root: folderOf(on).root,
    koyo: KOYO,
    foreground: true,
    service: false,
    followed: undefined,
    onHost: false,
    providers: [new FakeProvider()],
    places: on.places,
    ready: () => {
      ready.resolve(undefined);
    },
  });
  await ready.promise;
  return { outcome, app: await connected(folderOf(on).socket) };
}

async function connected(socket: string): Promise<LineClient> {
  const client = await LineClient.connect(socket);
  clients.push(client);
  await client.hello();
  return client;
}

/** What `client` is answered asking `method`, as request `id`. */
async function asked(client: LineClient, id: number, method: string, params: unknown):
Promise<unknown> {
  client.request(id, method, params);
  const received = await client.next();
  return received.kind === "line" ? received.line : received;
}

/** What `client` is answered reporting that chat `chat`'s CLI is idle, as request `id`. */
async function report(client: LineClient, id: number, chat: string): Promise<unknown> {
  const params = { provider: "fake", chat, event: "idle", payload: {} };
  return await asked(client, id, "cli.report", params);
}

test("a container's socket opens as a chat in it starts, and takes the reports of that "
  + "container's CLI chats alone", async () => {
  const on = server(() => NOTHING);
  const host = await started(on);
  const launched = { result: { state: "ready" } };
  const chats = [{ chat: OURS, name: "ledger-fix" }, { chat: THEIRS, name: "billing" }];
  for (const { chat, name } of chats) {
    const params = { provider: "fake", chat, cwd: checkout(on, name) };
    expect(await asked(host.app, 1, "cli.launch", params)).toMatchObject(launched);
  }

  const inside = await connected(socketOf(on, "ledger-fix"));
  expect(await report(inside, 1, OURS)).toMatchObject({ id: 1, result: { output: "" } });
  expect(await report(inside, 2, THEIRS)).toMatchObject({ id: 2, ...REFUSED });
  expect(await asked(inside, 3, "threads.watch", {})).toMatchObject({ id: 3, ...REFUSED });
  expect(await report(host.app, 2, THEIRS)).toMatchObject({ id: 2, result: { output: "" } });

  host.app.request(3, "shutdown", {});
  await host.outcome;
  expect(existsSync(socketOf(on, "ledger-fix"))).toBe(false);
});

test("a container's socket opens as the host starts, for the CLI chats kept in it", async () => {
  const on = server(() => NOTHING);
  mkdirSync(folderOf(on).root, { recursive: true });
  const store = Store.open(folderOf(on).database);
  store.addCliChat(CliChatId.parse(OURS), "fake", checkout(on, "ledger-fix"));
  store.addCliChat(CliChatId.parse(THEIRS), "fake", checkout(on, "billing"));
  store.addCliChat(CliChatId.parse(HERE), "fake", scratch());
  store.close();
  const host = await started(on);

  expect(readdirSync(folderOf(on).containers).toSorted()).toStrictEqual(
    ["billing.sock", "ledger-fix.sock"],
  );
  const inside = await connected(socketOf(on, "ledger-fix"));
  expect(await report(inside, 1, OURS)).toMatchObject({ id: 1, result: { output: "" } });
  expect(await report(inside, 2, THEIRS)).toMatchObject({ id: 2, ...REFUSED });
  expect(await report(inside, 3, HERE)).toMatchObject({ id: 3, ...REFUSED });
  host.app.request(1, "shutdown", {});
  await host.outcome;
});
