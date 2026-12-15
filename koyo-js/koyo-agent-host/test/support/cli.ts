import type { Launch } from "../../src/protocol/cli";
import type { CliChat, ProviderCli } from "../../src/providers/cli";
import { type Config, DEFAULT_CONFIG, type Provider } from "../../src/providers/provider";
import { scratch } from "./scratch";

/** The `koyo` that starts the chats on the test bench, and the data folder it serves. */
export const KOYO = "/Applications/Koyo.app/Contents/MacOS/koyo";
export const DATA = "/Users/dev/Library/Application Support/Koyo";

/** Koyo's settings with its tools on, and whatever `change` says. */
export function koyoSettings(change: Partial<Config> = {}): Config {
  return { ...DEFAULT_CONFIG, koyoTools: KOYO, ...change };
}

/** A launch that wasn't refused. */
export function ready(launch: Launch): Extract<Launch, { state: "ready" }> {
  if (launch.state !== "ready") {
    throw new Error(`Refused: ${launch.message}`);
  }
  return launch;
}

/** A chat to start, with its provider's files in a folder of the test's own. */
export function cliChat(change: Partial<CliChat> = {}): CliChat {
  return {
    cwd: "/work",
    conversation: null,
    ask: null,
    koyo: { program: KOYO, dataDir: DATA, door: null },
    files: scratch(),
    ...change,
  };
}

/** `provider`'s own CLI, which it has. */
export function cliOf(provider: Provider): ProviderCli {
  if (provider.cli === undefined) {
    throw new Error(`${provider.id} has no CLI of its own.`);
  }
  return provider.cli;
}
