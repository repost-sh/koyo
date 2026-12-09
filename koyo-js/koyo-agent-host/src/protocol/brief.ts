import { z } from "zod";

/**
 * What a chat was created to do, which every session of it is told after the agent's own system
 * prompt (`setup/brief.ts`), so compacting the conversation never loses it: `environment` sets
 * up its project's environment for Koyo Cloud (docs/cloud.md 4.2).
 */
export const Brief = z.enum(["environment"]);
export type Brief = z.infer<typeof Brief>;
