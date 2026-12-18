//! What a chat's response said of a provider account's subscription limits, as `AccountLimits` in
//! `koyo-js/koyo-agent-host/src/protocol/limits.ts` has it but for the limits of some models alone,
//! which the host keeps for the pool alone: the `account.limits` event, scoped to the provider it
//! came from.

use serde::{Deserialize, Serialize};

use super::ids::Time;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitStatus {
    Allowed,
    AllowedWarning,
    Rejected,
}

/// The window a response was measured against, as Claude Code names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitWindowName {
    FiveHour,
    SevenDay,
    SevenDayOpus,
    SevenDaySonnet,
    /// The week of some models alone, as Claude Code's `rateLimitType` still names one.
    SevenDayOverageIncluded,
    Overage,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitWindow {
    /// The fraction of the window used: 0–1, past 1 when usage legitimately ran past its cap.
    pub utilization: f64,
    pub resets_at: Time,
    pub status: Option<LimitStatus>,
}

fn default_provider() -> String {
    "claude".to_owned()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountLimits {
    #[serde(default = "default_provider")]
    pub provider: String,
    /// The account the process that said them was started as, as the gateway gave it: `None`
    /// when it was given none, or its provider names none.
    pub account: Option<String>,
    pub status: LimitStatus,
    pub window: Option<LimitWindowName>,
    pub utilization: Option<f64>,
    pub resets_at: Option<Time>,
    pub five_hour: Option<LimitWindow>,
    pub seven_day: Option<LimitWindow>,
}
