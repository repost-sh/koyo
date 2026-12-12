import { createRequire } from "node:module";
import { join } from "node:path";

interface CliModule {
  readonly parse: (argv: readonly string[]) => { readonly config?: string };
  readonly readConfigFile: (config?: string) => Promise<Record<string, unknown>>;
  readonly setDefaults: (
    cliArgs: Record<string, unknown>,
    configArgs: Record<string, unknown>,
  ) => Promise<Record<string, unknown>>;
}

interface MainModule {
  readonly runCodeServer: (args: Record<string, unknown>) => Promise<{
    readonly dispose: () => Promise<void>;
  }>;
}

interface WrapperModule {
  readonly wrapper: {
    readonly onDispose: (handler: () => Promise<void>) => void;
    readonly exit: (error?: unknown) => void;
  };
}

/**
 * Starts code-server directly in this Node process instead of through out/node/entry.js's parent
 * wrapper, halving server RAM and removing the second Node startup on cold launch.
 */
const arg = process.argv[2];
if (arg === undefined || arg === "") {
  throw new Error("missing code-server root path");
}
const root = arg;
const requireFromRoot = createRequire(join(root, "package.json"));

function loadModule(relative: string): unknown {
  return requireFromRoot(join(root, relative));
}

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function isCli(value: unknown): value is CliModule {
  return isObject(value)
    && typeof value["parse"] === "function"
    && typeof value["readConfigFile"] === "function"
    && typeof value["setDefaults"] === "function";
}

function isMain(value: unknown): value is MainModule {
  return isObject(value) && typeof value["runCodeServer"] === "function";
}

function isWrapper(value: unknown): value is WrapperModule {
  return isObject(value)
    && isObject(value["wrapper"])
    && typeof value["wrapper"]["onDispose"] === "function"
    && typeof value["wrapper"]["exit"] === "function";
}

const cli = loadModule("out/node/cli");
const main = loadModule("out/node/main");
const wrapperMod = loadModule("out/node/wrapper");
if (!isCli(cli) || !isMain(main) || !isWrapper(wrapperMod)) {
  throw new Error("unexpected code-server module layout");
}

process.env["CODE_SERVER_PARENT_PID"] = String(process.pid);
process.env["NODE_EXEC_PATH"] = process.execPath;

const run = async (): Promise<void> => {
  const cliArgs = cli.parse(process.argv.slice(3));
  const configArgs = await cli.readConfigFile(cliArgs.config);
  const args = await cli.setDefaults(cliArgs, configArgs);
  const server = await main.runCodeServer(args);
  wrapperMod.wrapper.onDispose(async () => {
    await server.dispose();
  });
};

run().catch((error: unknown) => {
  process.stderr.write(`${String(error)}\n`);
  wrapperMod.wrapper.exit(error);
});
