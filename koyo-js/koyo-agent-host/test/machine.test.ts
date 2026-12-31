import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { afterEach, describe, expect, test } from "bun:test";

import { NO_MACHINE, readMachine } from "../src/daemon/machine";
import { removeScratch, scratch } from "./support/scratch";

/** `machine.json` as Koyo writes it (`koyo-rs/koyo-agent/tests/fixtures.rs` holds it too). */
const WRITTEN = fileURLToPath(new URL("fixtures/machine.json", import.meta.url));

afterEach(removeScratch);

describe("the machine's settings", () => {
  test("read as Koyo writes them, where each program is left to Koyo's own lookup", () => {
    expect(readMachine(WRITTEN)).toStrictEqual({
      antigravityProfile: {
        id: "work",
        dir: "/Users/ana/Library/Application Support/Koyo/agents/antigravity/profiles/work",
        authMethod: "oauth_personal",
        gcpProject: null,
        gcpLocation: null,
      },
      antigravitySandbox: false,
      cli: {
        claude: {
          arguments: ["--append-system-prompt", "Answer in Portuguese."],
          environment: { ANTHROPIC_BASE_URL: "https://gateway.example.com" },
        },
      },
    });
  });

  test("say nothing where there's no file, nor where it can't be read", () => {
    const folder = scratch();
    expect(readMachine(join(folder, "machine.json"))).toStrictEqual(NO_MACHINE);
    const torn = join(folder, "torn.json");
    writeFileSync(torn, "{ \"cli\": ");
    expect(readMachine(torn)).toStrictEqual(NO_MACHINE);
    const other = join(folder, "other.json");
    writeFileSync(other, JSON.stringify({ cli: 7 }));
    expect(readMachine(other)).toStrictEqual(NO_MACHINE);
  });
});
