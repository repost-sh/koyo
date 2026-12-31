import { z } from "zod";

import { ThreadId } from "./ids";

const Count = z.int().nonnegative();

export const SwarmMemberState = z.enum(["working", "waiting", "stopped", "killed"]);
export type SwarmMemberState = z.infer<typeof SwarmMemberState>;

export const SwarmGoal = z.object({
  title: z.string(),
  line: z.string(),
});
export type SwarmGoal = z.infer<typeof SwarmGoal>;

export const SwarmThread = z.object({
  id: z.string(),
  title: z.string(),
  goal: z.string(),
  members: z.array(z.string()),
});
export type SwarmThread = z.infer<typeof SwarmThread>;

export const SwarmMember = z.object({
  name: z.string(),
  role: z.string(),
  state: SwarmMemberState,
  model: z.string().nullable(),
  workspace: z.string().nullable(),
  task: z.string().nullable(),
  threadId: ThreadId.nullable(),
  lastSeq: Count,
});
export type SwarmMember = z.infer<typeof SwarmMember>;

export const SwarmPost = z.object({
  seq: Count,
  author: z.string(),
  text: z.string(),
  kind: z.string().nullable(),
  channel: z.string().nullable(),
  at: z.string().nullable(),
});
export type SwarmPost = z.infer<typeof SwarmPost>;

export const SwarmScreenshot = z.object({
  path: z.string(),
  caption: z.string(),
  author: z.string(),
  seq: Count,
});
export type SwarmScreenshot = z.infer<typeof SwarmScreenshot>;

export const Swarm = z.object({
  id: z.string(),
  title: z.string(),
  goal: SwarmGoal.nullable(),
  threads: z.array(SwarmThread),
  members: z.array(SwarmMember),
  posts: z.array(SwarmPost),
  screenshots: z.array(SwarmScreenshot),
});
export type Swarm = z.infer<typeof Swarm>;

export const Artifact = z.object({
  path: z.string(),
  title: z.string(),
  summary: z.string().nullable(),
  userFacing: z.boolean(),
  requestFeedback: z.boolean(),
  content: z.string().nullable(),
});
export type Artifact = z.infer<typeof Artifact>;
