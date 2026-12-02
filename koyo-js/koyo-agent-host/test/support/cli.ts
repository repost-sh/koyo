import type { CliChat, ProviderCli } from "../../src/providers/cli";
import type { Provider } from "../../src/providers/provider";
import { scratch } from "./scratch";

/** The `koyo` that starts the chats on the test bench, and the data folder it serves. */
export const KOYO = "/Applications/Koyo.app/Contents/MacOS/koyo";
export const DATA = "/Users/dev/Library/Application Support/Koyo";

/** A chat to start, with its provider's files in a folder of the test's own. */
export function cliChat(change: Partial<CliChat> = {}): CliChat {
  return {
    cwd: "/work",
    conversation: null,
    ask: null,
    koyo: { program: KOYO, dataDir: DATA },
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
