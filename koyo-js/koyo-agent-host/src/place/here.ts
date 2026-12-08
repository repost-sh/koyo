import { statSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";

import { getSessionMessages } from "@anthropic-ai/claude-agent-sdk";

import { followed, keepFile } from "../providers/shared/files";
import type { Place } from "./place";

/**
 * Claude's configuration folder, where it keeps its conversations and its settings: this
 * process's `CLAUDE_CONFIG_DIR`, which the Agent SDK in it reads Claude's files by, else `.claude`
 * in the home folder. The host sets it once as it starts, to what the gateway gives a process
 * then (on a host, Koyo's copy's: docs/hosts.md 5.2), and starts again when that changes.
 */
export function claudeHome(): string {
  return (process.env["CLAUDE_CONFIG_DIR"] ?? join(homedir(), ".claude")).normalize("NFC");
}

/** `cwd` as the SDK names a folder after it on this machine: its real path, composed on a Mac. */
export function realPathHere(cwd: string): string {
  const real = followed(resolve(cwd));
  return process.platform === "darwin" ? real.normalize("NFC") : real;
}

/** The folder `folder` of this machine, where the host's own processes and files are the chat's. */
export function here(folder: string): Place {
  return {
    process: (o) => o,
    write: async (path, text) => {
      await keepFile(path, text);
    },
    carry: async () => {
      await Promise.resolve();
    },
    written: async (files) => await Promise.resolve(files.map((file) => {
      return [file, statSync(resolve(folder, file), { throwIfNoEntry: false })?.mtimeMs ?? 0];
    })),
    conversation: async (sessionId, limit) => {
      return await getSessionMessages(sessionId, {
        dir: folder,
        ...(limit === undefined ? {} : { limit }),
      });
    },
    cliFiles: (files) => files,
    environment: (env) => env,
    koyoTools: true,
  };
}
