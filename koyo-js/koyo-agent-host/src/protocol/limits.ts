import { z } from "zod";

import { ProviderId, Time } from "./model";

/** How a subscription limit stands, as a response's rate-limit headers say. */
export const LimitStatus = z.enum(["allowed", "allowed_warning", "rejected"]);
export type LimitStatus = z.infer<typeof LimitStatus>;

/** One window of the account's subscription limits. */
export const LimitWindow = z.object({
  /** The fraction of the window used: 0-1, past 1 when usage legitimately ran past its cap. */
  utilization: z.number().nonnegative(),
  resetsAt: Time,
  status: LimitStatus.nullable(),
});
export type LimitWindow = z.infer<typeof LimitWindow>;

/**
 * A limit of the account's that only some models' use counts toward, which Claude names by an id
 * that says nothing of them (`usageScopes`): its id, and its window, which says no status.
 */
export const UsageScope = LimitWindow.omit({ status: true }).extend({ id: z.string() });
export type UsageScope = z.infer<typeof UsageScope>;

/**
 * A provider account's subscription limits as a chat's last response said them: which provider
 * they belong to, how it stands, the window it was measured against, each window reported, the
 * limits of some models alone, and which of those the reply's use counted toward, of what model.
 */
export const AccountLimits = z.object({
  provider: ProviderId.default("claude"),
  /** The account the process that said them was started as, as the gateway gave it, if any. */
  account: z.string().nullable(),
  status: LimitStatus,
  window: z.enum([
    "five_hour",
    "seven_day",
    "seven_day_opus",
    "seven_day_sonnet",
    "seven_day_overage_included",
    "overage",
  ]).nullable(),
  utilization: z.number().nonnegative().nullable(),
  resetsAt: Time.nullable(),
  fiveHour: LimitWindow.nullable(),
  sevenDay: LimitWindow.nullable(),
  /** The limits of some models alone, by id; none where the reply said none. */
  scopes: z.array(UsageScope),
  /** The id of the limit of some models alone the reply's use counted toward, if it said one. */
  claimed: z.string().nullable(),
  /**
   * The name of the model that gave the reply, as the models its process lists name it: null
   * where no reply was heard yet, or no model listed runs it.
   */
  model: z.string().nullable(),
});
export type AccountLimits = z.infer<typeof AccountLimits>;
