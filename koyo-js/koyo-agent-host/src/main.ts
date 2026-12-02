import { parseArgs } from "node:util";

import { run } from "./daemon/daemon";
import { errorMessage, levelNamed, log, setLevel } from "./log";
import { AntigravityProvider } from "./providers/antigravity/provider";
import { ClaudeProvider } from "./providers/claude/provider";
import { answer, FakeProvider } from "./providers/fake";
import { GeminiCliProvider } from "./providers/gemini/provider";
import { OpencodeProvider } from "./providers/opencode/provider";
import type { Provider } from "./providers/provider";
import { type Env, loginEnvironment } from "./providers/shared/environment";

const USAGE = "usage: koyo-agent-host --dir <folder> [--foreground]";

interface Args {
  readonly dir: string;
  readonly foreground: boolean;
}

/** The command line, or `undefined` when it isn't one the host takes. */
function args(): Args | undefined {
  try {
    const { values } = parseArgs({
      options: { dir: { type: "string" }, foreground: { type: "boolean" } },
    });
    return values.dir === undefined
      ? undefined
      : { dir: values.dir, foreground: values.foreground === true };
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
const providers: Provider[] = fake
  ? [new FakeProvider({ onStart: answer })]
  : [
      new ClaudeProvider({ environment }),
      new AntigravityProvider({ environment }),
      new GeminiCliProvider({ environment }),
      new OpencodeProvider({ environment }),
    ];
await run({
  root: given.dir,
  foreground: given.foreground,
  providers,
  ready: () => {
    process.stdout.write("ready\n");
  },
});
process.exit(0);
