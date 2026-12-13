import { readdirSync, rmSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";

import { getSessionMessages } from "@anthropic-ai/claude-agent-sdk";

import { followed, keepFile } from "../providers/shared/files";
import { readBytes, writeBytes } from "../threads/attachments";
import type { KoyoServer, Place } from "./place";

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

/** How an agent on this machine starts Koyo's MCP server, of `koyo`: `koyo mcp`. */
export function koyoServerHere(koyo: string): KoyoServer {
  return { command: koyo, args: ["mcp"] };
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
    claude: claudeHome(),
    realPath: async () => await Promise.resolve(realPathHere(folder)),
    readAt: async (path, offset) => await Promise.resolve(readBytes(path, offset)),
    writeAt: async (path, offset, data) => {
      writeBytes(path, offset, data);
      await Promise.resolve();
    },
    list: async (from, names) => {
      return await Promise.resolve(names.flatMap((name) => filesAt(from, name)));
    },
    remove: async (paths) => {
      for (const path of paths) {
        rmSync(path, { recursive: true, force: true });
      }
      await Promise.resolve();
    },
    cliFiles: (files) => files,
    environment: (env) => env,
    koyoServer: koyoServerHere,
  };
}

/**
 * The files at `name` in `folder`, by their paths from it: itself if it's a file, every file under
 * it if it's a folder, following it if it's a link; none when there's nothing there.
 */
function filesAt(folder: string, name: string): string[] {
  const found = statSync(join(folder, name), { throwIfNoEntry: false });
  if (found?.isDirectory() === true) {
    return filesUnder(folder, name);
  }
  return found?.isFile() === true ? [name] : [];
}

/** The files under the folder `folder`/`name`, by their paths from `folder`, following no link. */
function filesUnder(folder: string, name: string): string[] {
  return readdirSync(join(folder, name), { withFileTypes: true }).flatMap((entry) => {
    const path = `${name}/${entry.name}`;
    if (entry.isDirectory()) {
      return filesUnder(folder, path);
    }
    return entry.isFile() ? [path] : [];
  });
}
