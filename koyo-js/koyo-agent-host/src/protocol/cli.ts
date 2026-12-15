import { z } from "zod";

import type { CliChatId } from "./ids";
import { type Beside, Effort, Mode, type ProviderId } from "./model";

/**
 * What the person chose for one provider's own CLI in Settings > Chat, from any of their devices
 * (`SetPreferences`). Each `null` leaves the choice to the CLI, but `mode`, which then follows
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
 * installed in it (`SetUpCli`): a chat in it has them once it's `done`.
 */
export type CliSetup = "needed" | "done";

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
export interface CliStatus {
  readonly program: string;
  readonly adds: string[];
  readonly arguments: string[];
  readonly setup: CliSetup | null;
  readonly instructions: string | null;
  readonly marksTitle: boolean;
  readonly takesChoices: boolean;
}

/** What starts a chat's CLI, or why nothing does, in words for the person. */
export type Launch = {
  readonly state: "ready";
  readonly program: string;
  readonly args: string[];
  /** The environment the CLI starts in, under what its terminal sets. */
  readonly env: Record<string, string>;
} | { readonly state: "refused"; readonly message: string };

/** What a CLI chat is doing, as its CLI last reported. */
export const CliChatState = z.enum(["idle", "working", "needs_you", "ended"]);
export type CliChatState = z.infer<typeof CliChatState>;

/** A CLI chat as lists show it. */
export interface CliChatSummary {
  readonly chat: CliChatId;
  readonly provider: ProviderId;
  readonly state: CliChatState;
  /** The conversation's title, when the CLI says one. */
  readonly title: string | null;
  /** How its last reply opens. */
  readonly said: string | null;
  /** What its CLI runs beside its turn, and goes on from as each ends. */
  readonly beside: Beside;
}

/**
 * What starts chat `chat` of `provider` in `cwd`, asked by `koyo cli-chat run` each time the
 * chat's terminal starts its process (`LaunchCliChat`). The CLI runs the host's own `koyo`
 * (`--koyo`) again to report, for the data folder the host is in.
 */
export interface LaunchParams {
  readonly provider: ProviderId;
  readonly chat: CliChatId;
  readonly cwd: string;
}

/**
 * What the CLI of chat `chat` said of itself, passed on by `koyo cli-chat report` as it came
 * (`ReportCliChat`): the name of the hook or command that ran, and what the CLI gave it.
 */
export interface ReportParams {
  readonly provider: ProviderId;
  readonly chat: CliChatId;
  readonly event: string;
  readonly payload: unknown;
}

/**
 * Sets Koyo up in `provider`'s own CLI, or takes it out again (`on` false), as the person asks
 * in Settings (`SetUpCli`).
 */
export interface SetupParams {
  readonly provider: ProviderId;
  readonly on: boolean;
}

/**
 * What the person asked chat `chat` as they opened it, before its CLI starts (`AskCliChat`): the
 * CLI starts with it as its first message, once.
 */
export interface AskParams {
  readonly chat: CliChatId;
  readonly text: string;
}
