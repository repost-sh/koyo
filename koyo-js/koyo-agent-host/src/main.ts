import { parseArgs } from "node:util";

import { run } from "./daemon/daemon";
import { folder } from "./daemon/folder";
import { errorMessage, levelNamed, log, setLevel } from "./log";
import { AntigravityProvider } from "./providers/antigravity/provider";
import { ClaudeProvider } from "./providers/claude/provider";
import { answer, FakeProvider } from "./providers/fake";
import { GeminiCliProvider } from "./providers/gemini/provider";
import { OpencodeProvider } from "./providers/opencode/provider";
import type { Provider } from "./providers/provider";
import { type Env, loginEnvironment } from "./providers/shared/environment";
import { type Given, readGiven } from "./providers/shared/given";
import { koyoHarnesses } from "./providers/shared/harnesses";

const USAGE = "usage: koyo-agent-host --dir <folder> --koyo <program> [--foreground] [--service]";

interface Args {
  readonly dir: string;
  /** Koyo's own program on this machine, which whoever starts the host names. */
  readonly koyo: string;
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
      },
    });
    const { dir, koyo, foreground, service } = values;
    return dir === undefined || koyo === undefined
      ? undefined
      : { dir, koyo, foreground: foreground === true, service: service === true };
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
const { data, given: givenFile, machine, harnessRole } = folder(given.dir);
const harnesses = koyoHarnesses(given.koyo, data, { machine, harnessRole });
const givenNow = (): Given => readGiven(givenFile);
const providers: Provider[] = fake
  ? [new FakeProvider({ onStart: answer })]
  : [
      new ClaudeProvider({
        environment,
        given: givenNow,
        harness: async (env) => await harnesses.find("claude", env),
      }),
      new AntigravityProvider({
        environment,
        given: givenNow,
        harness: async (env) => await harnesses.find("antigravity", env),
      }),
      new GeminiCliProvider({
        environment,
        given: givenNow,
        harness: async (env) => await harnesses.find("gemini", env),
      }),
      new OpencodeProvider({
        environment,
        given: givenNow,
        harness: async (env) => await harnesses.find("opencode", env),
      }),
    ];
await run({
  root: given.dir,
  koyo: given.koyo,
  foreground: given.foreground,
  service: given.service,
  providers,
  ready: () => {
    process.stdout.write("ready\n");
  },
});
process.exit(0);
