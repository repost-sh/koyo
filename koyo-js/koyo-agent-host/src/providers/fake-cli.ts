import { z } from "zod";

import { CliChatState, type Launch } from "../protocol/cli";
import { Beside, Mode, type ProviderId } from "../protocol/model";
import { type CliReport, type Koyo, reporter } from "./cli";

/** The fake provider's CLI is the shell, given a few lines to run. */
export const FAKE_CLI = "/bin/sh";

/**
 * What starts the fake provider's CLI as a chat in `conversation`: it echoes what it's told and
 * reports as a real one does, through the `koyo` that started it: idle in its conversation as
 * it starts, at work on each line, idle again with what it said, and ended as its input ends.
 */
export function fakeLaunch(koyo: Koyo, provider: ProviderId, conversation: string): Launch {
  const report = (event: string): string => reporter(koyo, provider, event);
  const script = [
    String.raw`printf '{"conversation":"%s"}' "$1" | ${report("idle")}`,
    String.raw`printf 'Fake CLI in conversation %s\n> ' "$1"`,
    "while IFS= read -r line; do",
    `  ${report("working")} </dev/null`,
    String.raw`  printf 'You said: %s\n> ' "$line"`,
    String.raw`  printf '{"said":"Heard you."}' | ${report("idle")}`,
    "done",
    `${report("ended")} </dev/null`,
  ].join("\n");
  return {
    state: "ready",
    program: FAKE_CLI,
    args: ["-c", script, "fake-cli", conversation],
    env: {},
  };
}

const Said = z.object({
  conversation: z.string().optional(),
  title: z.string().optional(),
  said: z.string().optional(),
  beside: Beside.optional(),
  mode: Mode.optional(),
});

/**
 * What the fake CLI reported: the event is the state, the payload what else it says. The
 * reporter prints the mode the chat last said it's in, which the host keeps for it.
 */
export function fakeReport(event: string, payload: unknown, mode: Mode | null): CliReport {
  const state = CliChatState.safeParse(event);
  const said = Said.safeParse(payload);
  return { state: state.data, ...said.data, output: mode ?? "" };
}
