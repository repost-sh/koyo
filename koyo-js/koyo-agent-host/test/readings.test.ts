import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { afterEach, describe, expect, test } from "bun:test";

import { Readings } from "../src/daemon/readings";
import type { AccountLimits } from "../src/protocol/limits";
import { FakeProvider } from "../src/providers/fake";
import { Store } from "../src/store/store";
import { Pictures } from "../src/threads/renditions";
import { Threads } from "../src/threads/threads";
import { prompt } from "./support/actor";
import { PLACES } from "./support/places";
import { CREATE } from "./support/records";
import { removeScratch, scratch } from "./support/scratch";
import { settle } from "./support/wait";

/** The file the host keeps of a reading of ana's heard at noon, which `koyo-gateway` reads too. */
const KEPT = fileURLToPath(new URL("fixtures/readings.json", import.meta.url));

/** What a reply of Fable's said of ana's limits, its use counted toward Fable's alone. */
const ANAS: AccountLimits = {
  provider: "claude",
  account: "ana@example.com",
  status: "allowed_warning",
  window: "seven_day",
  utilization: 0.82,
  resetsAt: "2026-11-15T08:00:00.000Z",
  fiveHour: { utilization: 0.31, resetsAt: "2026-11-11T20:00:00.000Z", status: "allowed" },
  sevenDay: { utilization: 0.82, resetsAt: "2026-11-15T08:00:00.000Z", status: "allowed_warning" },
  scopes: [
    { id: "264d05e766ec", utilization: 0.57, resetsAt: "2026-12-24T08:00:00.000Z" },
    { id: "9f1c2a7b3e44", utilization: 1, resetsAt: "2026-12-31T08:00:00.000Z" },
  ],
  claimed: "264d05e766ec",
  model: "Fable 5.2",
};

const NOON = "2026-11-11T12:00:00.000Z";

const stores: Store[] = [];
afterEach(() => {
  for (const store of stores.splice(0)) {
    store.close();
  }
  removeScratch();
});

function json(path: string): unknown {
  return JSON.parse(readFileSync(path, "utf8"));
}

describe("the usage the chats heard", () => {
  test("is each account's newest reading, stamped with when the host heard it", async () => {
    const file = join(scratch(), "readings.json");
    const store = Store.open(":memory:");
    stores.push(store);
    const provider = new FakeProvider();
    const threads = new Threads({
      store,
      providers: [provider],
      attachments: scratch(),
      pictures: Pictures.open(scratch(), scratch()),
      koyo: "/Applications/Koyo.app/Contents/MacOS/koyo",
      machine: "/not/here/machine.json",
      readings: file,
      places: PLACES,
      now: () => NOON,
    });
    const thread = threads.create(CREATE);
    threads.actor(thread.id).send(prompt("Find the flaky test."), "auto");
    provider.session.started();
    provider.session.report({ type: "limits", limits: { ...ANAS, account: null } });
    await settle();
    expect(() => readFileSync(file)).toThrow();
    provider.session.report({ type: "limits", limits: ANAS });
    await settle();
    expect(json(file)).toStrictEqual(json(KEPT));
  });

  test("keeps what an earlier host kept, beside the newer readings", () => {
    const file = join(scratch(), "readings.json");
    new Readings(file).heard(ANAS, NOON);
    const later = new Readings(file);
    const bobs = { ...ANAS, account: "bob@example.com", fiveHour: null, scopes: [] };
    later.heard(bobs, "2026-11-11T12:05:00.000Z");
    const kept = json(KEPT);
    expect(json(file)).toStrictEqual({
      ...(typeof kept === "object" ? kept : {}),
      "bob@example.com": {
        measuredAt: 1794398700,
        fiveHour: null,
        sevenDay: { utilization: 0.82, resetsAt: 1794729600 },
        scopes: [],
      },
    });
  });
});
