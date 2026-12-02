import { log } from "../log";
import type { ChatView } from "../providers/provider";
import type { ThreadState } from "./state";

/**
 * Asks the provider for a title and makes one of its reply, written only while the seed is still
 * the title, by what `step` runs.
 */
export function askForTitle(
  provider: ChatView,
  state: ThreadState,
  prompt: string,
  step: (write: () => void) => void,
): void {
  provider.title(prompt, state.thread.cwd).then((reply) => {
    if (reply === undefined) {
      return;
    }
    step(() => {
      state.applyTitle(reply);
    });
  }, (error: unknown) => {
    log.warn("A title didn't come", error);
  });
}
