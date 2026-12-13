import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

import { afterEach, expect, test } from "bun:test";
import { z } from "zod";

import { folder } from "../src/daemon/folder";
import { events } from "../src/protocol/events";
import { LineReader } from "../src/server/lines";
import { prompt } from "./support/actor";
import { createdThread, LineClient } from "./support/line-client";
import { CREATE } from "./support/records";
import { removeScratch, scratch } from "./support/scratch";

afterEach(removeScratch);

const MAIN = join(import.meta.dir, "../src/main.ts");

/**
 * How long a gateway's stop or start is left before the host is looked at: past its look at whom
 * the device follows, each second.
 */
const GATEWAY_STEP_MS = 1_200;

const Changed = z.object({ event: z.literal("thread.changed"), params: events["thread.changed"] });

/** The host's first line on stdout. */
async function firstLine(stdout: ReadableStream<Uint8Array>): Promise<string | undefined> {
  const reader = new LineReader(1024);
  for await (const chunk of stdout) {
    const read = reader.push(chunk);
    if (read.kind === "lines" && read.lines.length > 0) {
      return read.lines[0];
    }
  }
  return undefined;
}

test("starts in its folder, answers a message and exits once asked to stop", async () => {
  const root = scratch();
  const koyo = "/Applications/Koyo.app/Contents/MacOS/koyo";
  const host = Bun.spawn([process.execPath, MAIN, "--dir", root, "--koyo", koyo, "--foreground"], {
    cwd: root,
    env: { ...process.env, KOYO_AGENT_PROVIDER: "fake" },
    stdout: "pipe",
    stderr: "ignore",
  });
  expect(await firstLine(host.stdout)).toBe("ready");

  const client = await LineClient.connect(folder(root).socket);
  await client.hello();
  client.request(1, "threads.create", { ...CREATE, provider: null });
  const thread = createdThread(await client.next());
  client.request(2, "threads.open", { threadId: thread.id, sinceSeq: null });
  client.request(3, "turns.send", {
    threadId: thread.id,
    prompt: prompt("Find the ledger's rounding bug."),
    delivery: "auto",
  });
  let answer: unknown;
  let completed = false;
  while (!completed) {
    const received = await client.next();
    const changed = Changed.safeParse(received.kind === "line" ? received.line : undefined);
    if (changed.success) {
      const { items, runs } = changed.data.params;
      answer = items.find((item) => item.kind === "assistant_text")?.payload ?? answer;
      completed = runs.some((run) => run.status === "completed");
    }
  }
  expect(answer).toStrictEqual({ text: "You said: Find the ledger's rounding bug." });

  client.request(4, "shutdown", {});
  expect(await host.exited).toBe(0);
});

test("runs in its Claude folder as a host, across its gateway's stop and start, and exits once "
  + "its device follows another", async () => {
  const data = scratch();
  const root = join(data, "agents");
  const { given, asHost } = folder(root);
  mkdirSync(dirname(given), { recursive: true });
  const copy = join(data, "harnesses", ".claude");
  const host = (main: string): string => JSON.stringify({
    main: main.repeat(64),
    given: { path: [join(data, "harnesses", ".local", "bin")], vars: { CLAUDE_CONFIG_DIR: copy } },
  });
  const token = JSON.stringify({ vars: { CLAUDE_CODE_OAUTH_TOKEN: "t" }, account: null });
  writeFileSync(asHost, host("a"));
  writeFileSync(given, token);
  const koyo = "/Applications/Koyo.app/Contents/MacOS/koyo";
  const command = [process.execPath, MAIN, "--dir", root, "--koyo", koyo, "--foreground"];
  const agents = Bun.spawn([...command, "--service"], {
    cwd: data,
    env: { ...process.env, KOYO_AGENT_PROVIDER: "fake" },
    stdout: "pipe",
    stderr: "pipe",
  });
  const said = new Response(agents.stderr).text();
  expect(await firstLine(agents.stdout)).toBe("ready");
  const serving = async (): Promise<unknown> =>
    await Promise.race([agents.exited, Bun.sleep(GATEWAY_STEP_MS).then(() => "serving")]);

  rmSync(given);
  expect(await serving()).toBe("serving");
  writeFileSync(given, token);
  expect(await serving()).toBe("serving");

  writeFileSync(asHost, host("b"));
  expect(await agents.exited).toBe(0);
  const lines = (await said).split("\n");
  expect(lines.filter((line) => line.includes("Claude's folder is"))).toHaveLength(1);
  expect(await said).toContain(`Claude's folder is ${copy}.`);
  expect(await said).toContain("Stopping: the main machine this device follows changed.");
});

test("takes its containers' Incus and folders from its command line, a server's otherwise",
  async () => {
    const root = scratch();
    const work = join(root, "work");
    const koyo = "/Applications/Koyo.app/Contents/MacOS/koyo";
    const site = ["--incus", join(root, "incus.sock"), "--work", work, "--home", join(root, "h")];
    const command = [process.execPath, MAIN, "--dir", root, "--koyo", koyo, "--foreground"];
    const host = Bun.spawn([...command, ...site], {
      cwd: root,
      env: { ...process.env, KOYO_AGENT_PROVIDER: "fake" },
      stdout: "pipe",
      stderr: "ignore",
    });
    expect(await firstLine(host.stdout)).toBe("ready");

    const client = await LineClient.connect(folder(root).socket);
    await client.hello();
    const cwd = join(work, "web", "repo");
    mkdirSync(cwd, { recursive: true });
    client.request(1, "threads.create", { ...CREATE, cwd, provider: null });
    createdThread(await client.next());
    expect(existsSync(join(folder(root).containers, "web.sock"))).toBe(true);
    client.request(2, "shutdown", {});
    expect(await host.exited).toBe(0);
  });

test("refuses a command line without its folder or its Koyo", async () => {
  for (const given of [[], ["--dir", scratch()]]) {
    const command = [process.execPath, MAIN, ...given];
    const host = Bun.spawn(command, { stdout: "ignore", stderr: "pipe" });
    expect(await host.exited).toBe(2);
    expect(await new Response(host.stderr).text())
      .toContain("usage: koyo-agent-host --dir <folder> --koyo <program>");
  }
});
