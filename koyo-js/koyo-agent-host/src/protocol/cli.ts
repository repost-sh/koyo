import { z } from "zod";

import { CliChatId } from "./ids";
import { Effort, Mode, ProviderId } from "./model";

/**
 * What the person set for one provider's own CLI in Settings > Chat. Each `null` leaves the
 * choice to the CLI, but `mode`, which then follows `defaultMode`. `arguments` go after Koyo's
 * own, so a flag of the person's wins where the CLI takes one value; `environment` goes over
 * the login shell's.
 */
export const CliConfig = z.object({
  model: z.string().min(1).nullable(),
  effort: Effort.nullable(),
  mode: Mode.nullable(),
  arguments: z.array(z.string()),
  environment: z.record(z.string(), z.string()),
});
export type CliConfig = z.infer<typeof CliConfig>;

/**
 * How a provider's chats run in its own CLI under Koyo's settings as they are: `command` is
 * what a new chat starts, the program then its arguments, and `instructions` what Koyo adds to
 * the CLI's own instructions, whether its instructions are on or off, `null` when the CLI takes
 * none or Koyo has none for it.
 */
export const CliStatus = z.object({
  command: z.array(z.string()),
  /** Whether the CLI takes Koyo's tools for one chat, so a chat in it has them while they're on. */
  tools: z.boolean(),
  instructions: z.string().nullable(),
});
export type CliStatus = z.infer<typeof CliStatus>;

/** What starts a chat's CLI, or why nothing does, in words for the person. */
export const Launch = z.discriminatedUnion("state", [
  z.object({
    state: z.literal("ready"),
    program: z.string().min(1),
    args: z.array(z.string()),
    /** The environment the CLI starts in, under what its terminal sets. */
    env: z.record(z.string(), z.string()),
  }),
  z.object({ state: z.literal("refused"), message: z.string() }),
]);
export type Launch = z.infer<typeof Launch>;

/** What a CLI chat is doing, as its CLI last reported. */
export const CliChatState = z.enum(["idle", "working", "needs_you", "ended"]);
export type CliChatState = z.infer<typeof CliChatState>;

/** A CLI chat as lists show it. */
export const CliChatSummary = z.object({
  chat: CliChatId,
  provider: ProviderId,
  state: CliChatState,
  /** The conversation's title, when the CLI says one. */
  title: z.string().nullable(),
  /** How its last reply opens. */
  said: z.string().nullable(),
});
export type CliChatSummary = z.infer<typeof CliChatSummary>;

export const cliMethods = {
  /**
   * What starts chat `chat` of `provider` in `cwd`, asked by `koyo cli-chat run` each time the
   * chat's terminal starts its process: `koyo` is that program, which the CLI runs again to
   * report, and `dataDir` the data folder it serves. Refused by a host no app told its settings.
   */
  "cli.launch": {
    params: z.object({
      provider: ProviderId,
      chat: CliChatId,
      cwd: z.string().min(1),
      koyo: z.string().min(1),
      dataDir: z.string().min(1),
    }),
    result: Launch,
  },
  /**
   * What the CLI of chat `chat` said of itself, passed on by `koyo cli-chat report` as it came:
   * the name of the hook or command that ran, and what the CLI gave it. `output` is what the
   * reporter prints for the CLI to read.
   */
  "cli.report": {
    params: z.object({
      provider: ProviderId,
      chat: CliChatId,
      event: z.string().min(1),
      payload: z.json(),
    }),
    result: z.object({ output: z.string() }),
  },
  /** Chat `chat` can't come back: the host forgets which conversation it was in. */
  "cli.forget": { params: z.object({ chat: CliChatId }), result: z.object({}) },
} satisfies Record<string, { params: z.ZodType; result: z.ZodType }>;
