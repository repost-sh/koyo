import { existsSync, mkdirSync, readdirSync } from "node:fs";

import { afterEach, expect, test } from "bun:test";

import { CliChatId } from "../src/protocol/ids";
import { NOTHING } from "../src/providers/shared/given";
import { CALLER_HEADER } from "../src/rpc/caller";
import { Store } from "../src/store/store";
import type { LineClient } from "./support/line-client";
import { overSocket } from "./support/rpc";
import { asked, folderOf, Running, socketOf } from "./support/running";
import { removeScratch, scratch } from "./support/scratch";
import { checkout, server } from "./support/server";

const OURS = "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a11";
const THEIRS = "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a12";
const HERE = "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a13";
const REFUSED = { error: { code: "not_allowed" } };
const UNKNOWN = { error: { code: "unknown_method" } };
const REPORTED = { provider: "fake", event: "idle" };

afterEach(() => {
  removeScratch();
});

/** What `client` is answered reporting that chat `chat`'s CLI is idle, as request `id`. */
async function report(client: LineClient, id: number, chat: string): Promise<unknown> {
  const params = { provider: "fake", chat, event: "idle", payload: {} };
  return await asked(client, id, "cli.report", params);
}

test("a container's socket opens as a chat in it starts, and takes the reports of that "
  + "container's CLI chats alone", async () => {
  const on = server(() => NOTHING);
  const host = await Running.start(on);
  const chats = [{ chat: OURS, name: "ledger-fix" }, { chat: THEIRS, name: "billing" }];
  for (const { chat, name } of chats) {
    const params = { provider: "fake", chat, cwd: checkout(on, name) };
    expect((await host.app.cli.launchCliChat(params)).launch.case).toBe("ready");
  }

  const inside = await host.door(socketOf(on, "ledger-fix"));
  expect(await report(inside, 1, OURS)).toMatchObject({ id: 1, result: { output: "" } });
  expect(await report(inside, 2, THEIRS)).toMatchObject({ id: 2, ...REFUSED });
  expect(await asked(inside, 3, "threads.watch", {})).toMatchObject({ id: 3, ...UNKNOWN });
  expect(await host.app.cli.reportCliChat({ ...REPORTED, chat: THEIRS }))
    .toMatchObject({ output: "" });
  const forwarded = overSocket(folderOf(on).forwarded);
  const door = { headers: { [CALLER_HEADER]: "container billing" } };
  expect(await forwarded.cli.reportCliChat({ ...REPORTED, chat: THEIRS }, door))
    .toMatchObject({ output: "" });

  await host.stop();
  expect(existsSync(socketOf(on, "ledger-fix"))).toBe(false);
});

test("a container's socket opens as a session of a chat of Koyo's chat view is given its place "
  + "there, whatever its provider", async () => {
  const on = server(() => NOTHING);
  const host = await Running.start(on);
  expect(existsSync(socketOf(on, "ledger-fix"))).toBe(false);
  await host.app.chats.createThread({ cwd: checkout(on, "ledger-fix"), provider: "fake" });

  expect(readdirSync(folderOf(on).containers)).toStrictEqual(["ledger-fix.sock"]);
  const inside = await host.door(socketOf(on, "ledger-fix"));
  expect(await asked(inside, 1, "threads.watch", {})).toMatchObject({ id: 1, ...UNKNOWN });
  await host.stop();
});

test("a container's socket opens as the host starts, for the CLI chats kept in it", async () => {
  const on = server(() => NOTHING);
  mkdirSync(folderOf(on).root, { recursive: true });
  const store = Store.open(folderOf(on).database);
  store.addCliChat(CliChatId.parse(OURS), "fake", checkout(on, "ledger-fix"));
  store.addCliChat(CliChatId.parse(THEIRS), "fake", checkout(on, "billing"));
  store.addCliChat(CliChatId.parse(HERE), "fake", scratch());
  store.close();
  const host = await Running.start(on);

  expect(readdirSync(folderOf(on).containers).toSorted()).toStrictEqual(
    ["billing.sock", "ledger-fix.sock"],
  );
  const inside = await host.door(socketOf(on, "ledger-fix"));
  expect(await report(inside, 1, OURS)).toMatchObject({ id: 1, result: { output: "" } });
  expect(await report(inside, 2, THEIRS)).toMatchObject({ id: 2, ...REFUSED });
  expect(await report(inside, 3, HERE)).toMatchObject({ id: 3, ...REFUSED });
  await host.stop();
});
