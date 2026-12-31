import { join } from "node:path";

import { z } from "zod";

import type {
  Swarm,
  SwarmMember,
  SwarmMemberState,
  SwarmPost,
  SwarmScreenshot,
} from "../../protocol/swarm";
import { parsedJson, readText } from "../shared/files";

const MAX_BOARD_POSTS = 200;
const SCREENSHOT_LINE = /^Screenshot:\s*(.+?)\s*\|\s*(.+)$/u;

const SwarmMetaFile = z.object({
  swarm_id: z.string().optional(),
});

const RawSwarmMember = z.object({
  conversation_id: z.string().optional(),
  role: z.string().optional(),
  phase: z.string().optional(),
  desired_state: z.string().optional(),
  wake_mode: z.string().optional(),
  workspace_mode: z.string().optional(),
  killed: z.boolean().optional(),
  applied_model: z.string().optional(),
  desired_model: z.string().optional(),
  model: z.string().optional(),
  last_read_seq: z.number().int().nonnegative().optional(),
});
type RawSwarmMember = z.infer<typeof RawSwarmMember>;

const SwarmMembersFile = z.object({
  title: z.string().optional(),
  members: z.record(z.string(), RawSwarmMember).optional(),
});

const SwarmPlanFile = z.object({
  goal: z.object({
    title: z.string().optional(),
    line: z.string().optional(),
  }).optional(),
  tasks: z.record(z.string(), z.string()).optional(),
  threads: z.array(z.object({
    id: z.string(),
    title: z.string(),
    goal: z.string().optional(),
    tasks: z.array(z.string()).optional(),
  })).optional(),
});

const RawBoardPost = z.object({
  seq: z.number().int().nonnegative(),
  agent: z.string(),
  text: z.string(),
  kind: z.string().optional(),
  channel: z.string().optional(),
  time: z.string().optional(),
});

/** Parsed local snapshot of an Antigravity swarm worker, retaining its local `conversationId`. */
export type LocalSwarmMember = SwarmMember & {
  readonly conversationId: string | null;
};

/** Parsed local snapshot of an Antigravity swarm directory. */
export type LocalSwarm = Omit<Swarm, "members"> & {
  readonly members: readonly LocalSwarmMember[];
};

/** Reads `.system_generated/swarm/` under `brainDir`; returns `null` when no swarm exists. */
export async function readLocalSwarm(
  brainDir: string,
  sessionId: string,
): Promise<LocalSwarm | null> {
  const swarmDir = join(brainDir, ".system_generated", "swarm");
  const membersParsed = SwarmMembersFile.safeParse(await readJson(join(swarmDir, "members.json")));
  if (!membersParsed.success || membersParsed.data.members === undefined) {
    return null;
  }
  const [metaRaw, planRaw, boardText] = await Promise.all([
    readJson(join(swarmDir, "swarm.json")),
    readJson(join(swarmDir, "plan.json")),
    readText(join(swarmDir, "board.jsonl")),
  ]);
  const metaParsed = SwarmMetaFile.safeParse(metaRaw);
  const planParsed = SwarmPlanFile.safeParse(planRaw);
  const tasks = planParsed.success ? (planParsed.data.tasks ?? {}) : {};
  const members = Object.entries(membersParsed.data.members)
    .map(([name, raw]) => toMember(name, raw, tasks[name]));
  const allPosts = parseBoard(boardText);
  const posts = allPosts.slice(-MAX_BOARD_POSTS);
  const screenshots = extractScreenshots(allPosts);
  const goalData = planParsed.success ? planParsed.data.goal : undefined;
  const goalTitle = goalData?.title?.trim() ?? "";
  const goal = goalTitle === ""
    ? null
    : { title: goalTitle, line: goalData?.line?.trim() ?? "" };
  const threads = (planParsed.success ? planParsed.data.threads ?? [] : []).map((thread) => ({
    id: thread.id,
    title: thread.title,
    goal: thread.goal ?? "",
    members: thread.tasks ?? [],
  }));
  const rawTitle = membersParsed.data.title?.trim() ?? "";
  const title = rawTitle === "" ? (goal?.title ?? "Swarm") : rawTitle;
  return {
    id: metaParsed.success ? (metaParsed.data.swarm_id ?? sessionId) : sessionId,
    title,
    goal,
    threads,
    members,
    posts,
    screenshots,
  };
}

function toMember(
  name: string,
  raw: RawSwarmMember,
  task: string | undefined,
): LocalSwarmMember {
  const convId = raw.conversation_id ?? "";
  return {
    name,
    conversationId: convId === "" ? null : convId,
    role: raw.role ?? (name === "coordinator" ? "coordinator" : "worker"),
    state: memberState(raw),
    model: raw.applied_model ?? raw.model ?? raw.desired_model ?? null,
    workspace: raw.workspace_mode ?? null,
    task: task ?? null,
    threadId: null,
    lastSeq: raw.last_read_seq ?? 0,
  };
}

function memberState(raw: RawSwarmMember): SwarmMemberState {
  if (raw.killed === true || raw.phase === "KILLED" || raw.desired_state === "KILLED") {
    return "killed";
  }
  if (raw.phase === "STOPPED" || raw.desired_state === "STOPPED") {
    return "stopped";
  }
  return raw.wake_mode === "working" ? "working" : "waiting";
}

function parseBoard(text: string | null): SwarmPost[] {
  if (text === null || text.trim() === "") {
    return [];
  }
  const posts: SwarmPost[] = [];
  for (const line of text.split("\n")) {
    const trimmed = line.trim();
    if (trimmed === "") {
      continue;
    }
    const parsed = RawBoardPost.safeParse(parsedJson(trimmed));
    if (parsed.success) {
      posts.push({
        seq: parsed.data.seq,
        author: parsed.data.agent,
        text: parsed.data.text,
        kind: parsed.data.kind ?? null,
        channel: parsed.data.channel ?? null,
        at: parsed.data.time ?? null,
      });
    }
  }
  return posts;
}

function extractScreenshots(posts: readonly SwarmPost[]): SwarmScreenshot[] {
  const found: SwarmScreenshot[] = [];
  for (const post of posts) {
    for (const line of post.text.split("\n")) {
      const match = SCREENSHOT_LINE.exec(line.trim());
      if (match?.[1] !== undefined && match[2] !== undefined) {
        found.push({
          path: match[1].trim(),
          caption: match[2].trim(),
          author: post.author,
          seq: post.seq,
        });
      }
    }
  }
  return found;
}

async function readJson(path: string): Promise<unknown> {
  const raw = await readText(path);
  return raw === null ? null : parsedJson(raw);
}
