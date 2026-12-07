import { z } from "zod";

import { CliChatId } from "./ids";
import { Beside, Effort, Mode, ProviderId } from "./model";

/**
 * What the person chose for one provider's own CLI in Settings > Chat, from any of their devices
 * (`preferences.set`). Each `null` leaves the choice to the CLI, but `mode`, which then follows
 * `defaultMode`.
 */
export const CliPreferences = z.object({
  model: z.string().min(1).nullable(),
  effort: Effort.nullable(),
  mode: Mode.nullable(),
});
export type CliPreferences = z.infer<typeof CliPreferences>;

/**
 * How the machine runs one provider's own CLI, as its `machine.json` says (docs/remote.md 6.5):
 * `arguments` go after Koyo's own, so a flag of the person's wins where the CLI takes one value;
 * `environment` goes over the login shell's.
 */
export const CliMachine = z.object({
  arguments: z.array(z.string()).default([]),
  environment: z.record(z.string(), z.string()).default({}),
});
export type CliMachine = z.infer<typeof CliMachine>;

/** How one provider's own CLI starts: the person's choices, and the machine's own. */
export type CliConfig = CliPreferences & CliMachine;

/**
 * Whether Koyo is set up in a CLI that takes Koyo's tools and instructions only from what's
 * installed in it (`cli.setup`): a chat in it has them once it's `done`.
 */
export const CliSetup = z.enum(["needed", "done"]);
export type CliSetup = z.infer<typeof CliSetup>;

/**
 * How a provider's chats run in its own CLI under Koyo's settings as they are. A new chat
 * starts `program` with `adds`, Koyo's own arguments, then `arguments`, what the person's
 * settings come to as they'd type them: their permissions, model and effort in the CLI's own
 * words, then their own arguments. `instructions` is what Koyo adds to the CLI's own
 * instructions, whether its instructions are on or off, `null` when Koyo has none for it or
 * isn't set up in it. `setup` is `null` for a CLI that takes Koyo's tools and instructions for
 * one chat, and so needs no setup. `marksTitle` says the CLI leads the title it gives its
 * terminal with a mark of what it's doing, which a chat's tab leaves out: Koyo marks the tab.
 * `takesChoices` says it starts with the model, effort and permission mode Koyo's settings
 * choose for it; one that takes none at launch has the person pick them in it.
 */
export const CliStatus = z.object({
  program: z.string().min(1),
  adds: z.array(z.string()),
  arguments: z.array(z.string()),
  setup: CliSetup.nullable(),
  instructions: z.string().nullable(),
  marksTitle: z.boolean(),
  takesChoices: z.boolean(),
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
  /** What its CLI runs beside its turn, and goes on from as each ends. */
  beside: Beside,
});
export type CliChatSummary = z.infer<typeof CliChatSummary>;

export const cliMethods = {
  /**
   * What starts chat `chat` of `provider` in `cwd`, asked by `koyo cli-chat run` each time the
   * chat's terminal starts its process. The CLI runs the host's own `koyo` (`--koyo`) again to
   * report, for the data folder the host is in.
   */
  "cli.launch": {
    params: z.object({
      provider: ProviderId,
      chat: CliChatId,
      cwd: z.string().min(1),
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
  /**
   * Sets Koyo up in `provider`'s own CLI, or takes it out again (`on` false): what gives the
   * CLI's chats Koyo's tools and instructions is installed in the CLI itself, with the CLI's
   * own command, for every session of it. The CLI then runs the host's own `koyo` for Koyo's
   * tools and to report, for the data folder the host is in. Asked by the person, in Settings.
   */
  "cli.setup": {
    params: z.object({ provider: ProviderId, on: z.boolean() }),
    result: z.object({}),
  },
  /**
   * What the person asked chat `chat` as they opened it, before its CLI starts: the CLI starts
   * with it as its first message, once. Asked by the app, which opens the chat's terminal after.
   */
  "cli.ask": {
    params: z.object({ chat: CliChatId, text: z.string().min(1) }),
    result: z.object({}),
  },
  /** Chat `chat` can't come back: the host forgets which conversation it was in. */
  "cli.forget": { params: z.object({ chat: CliChatId }), result: z.object({}) },
} satisfies Record<string, { params: z.ZodType; result: z.ZodType }>;
