import { parseArgs } from "node:util";

import { run } from "./daemon/daemon";
import { folder } from "./daemon/folder";
import { errorMessage, levelNamed, log, setLevel } from "./log";
import { HANDSHAKE_LIMIT } from "./pipes/window";
import { claudeHome } from "./place/here";
import { CONTAINER_HOME, INCUS, Places, WORK } from "./place/place";
import { AntigravityProvider } from "./providers/antigravity/provider";
import { ClaudeProvider } from "./providers/claude/provider";
import { FakeProvider } from "./providers/fake";
import { answer } from "./providers/fake-answer";
import { GeminiCliProvider } from "./providers/gemini/provider";
import { OpencodeProvider } from "./providers/opencode/provider";
import type { Provider } from "./providers/provider";
import { type Env, loginEnvironment } from "./providers/shared/environment";
import { stampOf } from "./providers/shared/files";
import { readAsHost, readGiven } from "./providers/shared/given";
import { koyoHarnesses } from "./providers/shared/harnesses";

const USAGE = "usage: koyo-agent-host --dir <folder> --koyo <program> [--foreground] [--service] "
  + "[--incus <socket>] [--work <folder>] [--home <folder>] [--doors <folder>]";

interface Args {
  readonly dir: string;
  /** Koyo's own program on this machine, which whoever starts the host names. */
  readonly koyo: string;
  /** Where the machine's containers are, a server's for each left out (`PlacesOptions`). */
  readonly incus: string;
  readonly work: string;
  readonly home: string;
  readonly doors: string | null;
  readonly foreground: boolean;
  /** Started by a service manager, which keeps it running: no exit for being idle. */
  readonly service: boolean;
}

/** The command line, or `undefined` when it isn't one the host takes. */
function args(): Args | undefined {
  try {
    const { values } = parseArgs({
      options: {
        dir: { type: "string" },
        koyo: { type: "string" },
        foreground: { type: "boolean" },
        service: { type: "boolean" },
        incus: { type: "string", default: INCUS },
        work: { type: "string", default: WORK },
        home: { type: "string", default: CONTAINER_HOME },
        doors: { type: "string" },
      },
    });
    const { dir, koyo, foreground, service, incus, work, home, doors } = values;
    if (dir === undefined || koyo === undefined) {
      return undefined;
    }
    return { dir, koyo, foreground: foreground === true, service: service === true, incus, work,
      home, doors: doors ?? null };
  } catch (error) {
    log.error(errorMessage(error));
    return undefined;
  }
}

const level = levelNamed(process.env["KOYO_LOG"] ?? "");
if (level !== undefined) {
  setLevel(level);
}
const given = args();
if (given === undefined) {
  log.error(USAGE);
  process.exit(2);
}
const fake = process.env["KOYO_AGENT_PROVIDER"] === "fake";
let sharedEnv: Promise<Env> | undefined;
const environment = async (): Promise<Env> => {
  sharedEnv ??= loginEnvironment();
  return await sharedEnv;
};
const dir = folder(given.dir);
const followed = stampOf(dir.asHost);
const host = readAsHost(dir.asHost);
const onHost = host !== undefined;
const claudeFolder = host?.given.vars["CLAUDE_CONFIG_DIR"];
if (claudeFolder !== undefined) {
  process.env["CLAUDE_CONFIG_DIR"] = claudeFolder;
}
log.info(`Claude's folder is ${claudeHome()}.`);
const givenNow = readGiven(dir.given);
const harnesses = koyoHarnesses(given.koyo, dir.data, {
  machine: dir.machine,
  asHost: dir.asHost,
  host,
  given: givenNow,
});
const places = new Places({
  koyo: given.koyo,
  incus: given.incus,
  work: given.work,
  home: given.home,
  doors: given.doors,
  data: dir.data,
  folder: dir.root,
  given: givenNow,
});
const providers: Provider[] = fake
  ? [new FakeProvider({ onStart: answer, places })]
  : [
      new ClaudeProvider({
        environment,
        given: givenNow,
        onHost,
        harness: async (env) => await harnesses.find("claude", env),
        places,
      }),
      new AntigravityProvider({
        environment,
        onHost,
        harness: async (env) => await harnesses.find("antigravity", env),
        places,
      }),
      new GeminiCliProvider({
        environment,
        onHost,
        harness: async (env) => await harnesses.find("gemini", env),
        places,
      }),
      new OpencodeProvider({
        environment,
        onHost,
        harness: async (env) => await harnesses.find("opencode", env),
      }),
    ];
await run({
  root: given.dir,
  koyo: given.koyo,
  foreground: given.foreground,
  service: given.service,
  followed,
  onHost,
  providers,
  places,
  handshake: HANDSHAKE_LIMIT,
  ready: () => {
    process.stdout.write("ready\n");
  },
});
process.exit(0);
