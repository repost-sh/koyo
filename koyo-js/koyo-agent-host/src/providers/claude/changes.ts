import type { PermissionMode, Query } from "@anthropic-ai/claude-agent-sdk";

import type { Effort, Mode } from "../../protocol/model";
import type { SessionChange, SessionSpec } from "../provider";
import { asks, PERMISSION } from "./options";

/** What a settings change asks of the live process, decided when the change is made. */
export interface Applying {
  readonly model?: string;
  readonly effort?: Effort;
  readonly fast?: boolean;
  readonly mode?: PermissionMode;
}

/**
 * What a session's process was opened with, which decides the modes it can move to: whether it
 * asks the person, and may bypass permissions; `mode: null` when Claude's settings chose.
 */
export interface Opened {
  readonly plan: boolean;
  readonly mode: Mode | null;
}

/** What of a live process takes a settings change. */
type Changed = Pick<Query, "setModel" | "applyFlagSettings" | "setPermissionMode">;

/**
 * The mode `spec` asks of a live process opened as `opened`, whose settings chose `settled` when
 * it was opened with no mode; `undefined` when only a new process can take it: Full access needs
 * the process to have been allowed it, every other mode a process that asks the person, and no
 * mode at all whatever Claude's settings would choose.
 */
export function target(
  spec: SessionSpec,
  opened: Opened,
  settled: PermissionMode | undefined,
): PermissionMode | undefined {
  const asking = asks(opened.plan, opened.mode);
  if (spec.plan) {
    return asking ? "plan" : undefined;
  }
  const mode = spec.permission;
  if (mode === null) {
    return settled === undefined || settled === "plan" ? undefined : settled;
  }
  if (mode === "full_access") {
    return opened.mode === "full_access" ? PERMISSION[mode] : undefined;
  }
  return asking ? PERMISSION[mode] : undefined;
}

/**
 * What the live process is to be asked for `change`, `next` the session's spec with it, or
 * `undefined` when only a new one can take it: no model or no effort means what a new process
 * reads from the person's settings (pitfall 28), and a mode the live process can't reach,
 * `mode` of `next` as `target` says it, needs a process opened with it.
 */
export function applying(
  change: SessionChange,
  next: SessionSpec,
  mode: PermissionMode | undefined,
): Applying | undefined {
  if ((change.model !== undefined && next.model === null)
    || (change.effort !== undefined && next.effort === null)) {
    return undefined;
  }
  const moded = change.permission !== undefined || change.plan !== undefined;
  if (moded && mode === undefined) {
    return undefined;
  }
  return {
    ...(change.model === undefined || next.model === null ? {} : { model: next.model }),
    ...(change.effort === undefined || next.effort === null ? {} : { effort: next.effort }),
    ...(change.fast === undefined ? {} : { fast: next.fast }),
    ...(moded && mode !== undefined ? { mode } : {}),
  };
}

/** Asks the live process `conversation` for what `change` applies. */
export async function apply(conversation: Changed, change: Applying): Promise<void> {
  if (change.model !== undefined) {
    await conversation.setModel(change.model);
  }
  if (change.effort !== undefined) {
    await conversation.applyFlagSettings({ effortLevel: change.effort });
  }
  if (change.fast !== undefined) {
    await conversation.applyFlagSettings({ fastMode: change.fast ? true : null });
  }
  if (change.mode !== undefined) {
    await conversation.setPermissionMode(change.mode);
  }
}
