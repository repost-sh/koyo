import { z } from "zod";

/**
 * Where a worktree was or is, as a chat's agent is told of a move (docs/hosts.md 5.1): the host
 * by its name, the system it runs, and the worktree's folder there.
 */
export const Place = z.object({
  host: z.string().min(1),
  system: z.string().min(1),
  folder: z.string().min(1),
});
export type Place = z.infer<typeof Place>;

/**
 * A move of a chat's worktree, which its agent is told of with the next turn it takes: where
 * the worktree was and where it is, and the files git ignores that came along, by their paths
 * in the worktree.
 */
export const Arrival = z.object({ from: Place, to: Place, files: z.array(z.string().min(1)) });
export type Arrival = z.infer<typeof Arrival>;
