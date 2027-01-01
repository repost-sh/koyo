//! Parsing for Grok's `/v1/billing?format=credits` and `/v1/billing` JSON responses into
//! [`GrokUsageReading`], matching Orca's weekly credit percentage and monthly limit logic.

use koyo_accounts::oauth::parse_reset_ts;
use serde::Deserialize;
use serde_json::Value;

use super::grok_cli::{GrokUsageReading, MONTHLY, MONTHLY_PERIOD_S, clean_text};
use super::model::{WEEKLY, WEEKLY_PERIOD_S};
use super::quota::{QuotaWindow, positive_reset_ts};

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BillingEnvelope {
    config: Option<BillingConfig>,
    #[serde(flatten)]
    flat: BillingConfig,
}

impl BillingEnvelope {
    fn into_config(self) -> Option<BillingConfig> {
        if let Some(config) = self.config {
            return Some(config);
        }
        self.flat.has_any_field().then_some(self.flat)
    }
}

/// Parsed billing config payload returned by `/v1/billing`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct BillingConfig {
    credit_usage_percent: Option<f64>,
    current_period: Option<UsagePeriod>,
    billing_period_start: Option<String>,
    billing_period_end: Option<String>,
    subscription_tier: Option<String>,
    monthly_limit: Option<Amount>,
    used: Option<Amount>,
    on_demand_cap: Option<Amount>,
    on_demand_used: Option<Amount>,
    prepaid_balance: Option<Amount>,
}

impl BillingConfig {
    fn has_any_field(&self) -> bool {
        self.credit_usage_percent.is_some()
            || self.current_period.is_some()
            || self.billing_period_start.is_some()
            || self.billing_period_end.is_some()
            || self.subscription_tier.is_some()
            || self.monthly_limit.is_some()
            || self.used.is_some()
            || self.on_demand_cap.is_some()
            || self.on_demand_used.is_some()
            || self.prepaid_balance.is_some()
    }
}

#[derive(Debug, Deserialize)]
struct UsagePeriod {
    #[serde(rename = "type")]
    kind: Option<String>,
    start: Option<String>,
    end: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Amount {
    val: Option<Value>,
}

impl Amount {
    fn number(&self) -> Option<f64> {
        match self.val.as_ref()? {
            Value::Number(num) => num.as_f64().filter(|n| n.is_finite()),
            Value::String(text) => text.parse::<f64>().ok().filter(|n| n.is_finite()),
            _ => None,
        }
    }
}

pub(super) fn parse_billing_config(raw: &[u8]) -> Option<BillingConfig> {
    let envelope: BillingEnvelope = serde_json::from_slice(raw).ok()?;
    envelope.into_config()
}

fn reading(
    email: Option<&str>,
    plan: Option<String>,
    now_s: f64,
    window: QuotaWindow,
) -> GrokUsageReading {
    GrokUsageReading {
        email: email.map(str::to_owned),
        plan,
        measured_at: now_s,
        windows: vec![window],
    }
}

pub(super) fn reading_from_credits(
    config: &BillingConfig,
    email: Option<&str>,
    now_s: f64,
) -> Option<GrokUsageReading> {
    let plan = clean_text(config.subscription_tier.as_deref());
    let prefer_weekly = config.credit_usage_percent.is_some() || plan.is_some();
    let window = prefer_weekly
        .then(|| weekly_window(config))
        .flatten()
        .or_else(|| monthly_window(config))?;
    Some(reading(email, plan, now_s, window))
}

pub(super) fn reading_from_fallback(
    credits: &BillingConfig,
    billing: &BillingConfig,
    email: Option<&str>,
    now_s: f64,
) -> Option<GrokUsageReading> {
    let plan = clean_text(credits.subscription_tier.as_deref())
        .or_else(|| clean_text(billing.subscription_tier.as_deref()));
    let window = monthly_window(billing).or_else(|| {
        (is_weekly_period_aligned(credits) && !is_free_tier(plan.as_deref())).then(|| QuotaWindow {
            label: WEEKLY.to_owned(),
            used_percent: 0.0,
            resets_at: period_end_ts(credits),
            period_s: WEEKLY_PERIOD_S,
        })
    })?;
    Some(reading(email, plan, now_s, window))
}

fn weekly_window(config: &BillingConfig) -> Option<QuotaWindow> {
    let percent = if let Some(value) = config.credit_usage_percent {
        value
    } else if is_free_tier(config.subscription_tier.as_deref())
        || has_ambiguous_zero(config)
        || monthly_window(config).is_some()
        || !is_weekly_period_aligned(config)
    {
        return None;
    } else {
        0.0
    };
    Some(QuotaWindow {
        label: WEEKLY.to_owned(),
        used_percent: percent.clamp(0.0, 100.0),
        resets_at: period_end_ts(config),
        period_s: WEEKLY_PERIOD_S,
    })
}

fn monthly_window(config: &BillingConfig) -> Option<QuotaWindow> {
    let limit = config.monthly_limit.as_ref().and_then(Amount::number)?;
    let used = config.used.as_ref().and_then(Amount::number)?;
    if limit <= 0.0 {
        return None;
    }
    Some(QuotaWindow {
        label: MONTHLY.to_owned(),
        used_percent: (used / limit * 100.0).clamp(0.0, 100.0),
        resets_at: period_end_ts(config),
        period_s: MONTHLY_PERIOD_S,
    })
}

fn period_end_ts(config: &BillingConfig) -> Option<f64> {
    let end = config
        .current_period
        .as_ref()
        .and_then(|period| period.end.as_deref())
        .or(config.billing_period_end.as_deref());
    positive_reset_ts(end)
}

fn is_weekly_period_aligned(config: &BillingConfig) -> bool {
    let Some(period) = config.current_period.as_ref() else {
        return false;
    };
    if period.kind.as_deref() != Some("USAGE_PERIOD_TYPE_WEEKLY") {
        return false;
    }
    same_ts(period.start.as_deref(), config.billing_period_start.as_deref())
        && same_ts(period.end.as_deref(), config.billing_period_end.as_deref())
}

fn same_ts(left: Option<&str>, right: Option<&str>) -> bool {
    match (parse_reset_ts(left), parse_reset_ts(right)) {
        (Some(a), Some(b)) => (a - b).abs() < 1e-3,
        _ => false,
    }
}

fn has_ambiguous_zero(config: &BillingConfig) -> bool {
    let zero_cap = config
        .on_demand_cap
        .as_ref()
        .and_then(Amount::number)
        .is_some_and(|v| v == 0.0);
    if zero_cap {
        return [config.on_demand_used.as_ref(), config.used.as_ref()]
            .into_iter()
            .flatten()
            .filter_map(Amount::number)
            .any(|v| v > 0.0);
    }
    [
        config.on_demand_cap.as_ref(),
        config.on_demand_used.as_ref(),
        config.prepaid_balance.as_ref(),
        config.monthly_limit.as_ref(),
        config.used.as_ref(),
    ]
    .into_iter()
    .flatten()
    .filter_map(Amount::number)
    .any(|v| v == 0.0)
}

fn is_free_tier(tier: Option<&str>) -> bool {
    let Some(tier) = clean_text(tier) else {
        return false;
    };
    tier.eq_ignore_ascii_case("free") || tier.eq_ignore_ascii_case("subscription_tier_free")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_live_billing_credits_weekly_usage() {
        let raw = br#"{
          "config": {
            "currentPeriod": {
              "type": "USAGE_PERIOD_TYPE_WEEKLY",
              "start": "2026-12-30T06:17:54.090+00:00",
              "end": "2027-01-06T06:17:54.090+00:00"
            },
            "creditUsagePercent": 9.0,
            "prepaidBalance": { "val": 0 },
            "billingPeriodStart": "2026-12-30T06:17:54.090+00:00",
            "billingPeriodEnd": "2027-01-06T06:17:54.090+00:00"
          }
        }"#;
        let config = parse_billing_config(raw).unwrap();
        let reading =
            reading_from_credits(&config, Some("dev@example.com"), 1_800_000_000.0).unwrap();
        assert_eq!(reading.email.as_deref(), Some("dev@example.com"));
        assert_eq!(reading.windows.len(), 1);
        assert_eq!(reading.windows[0].label, WEEKLY);
        assert!((reading.windows[0].used_percent - 9.0).abs() < 1e-6);
        assert!(reading.windows[0].resets_at.is_some());
    }

    #[test]
    fn parses_monthly_billing_fallback() {
        let credits = parse_billing_config(br#"{"config":{"subscriptionTier":"Pro"}}"#).unwrap();
        let plain = parse_billing_config(
            br#"{"config":{"monthlyLimit":{"val":100},"used":{"val":25},"billingPeriodEnd":"2027-02-01T00:00:00Z"}}"#,
        )
        .unwrap();
        let reading =
            reading_from_fallback(&credits, &plain, Some("dev@example.com"), 1_800_000_000.0)
                .unwrap();
        assert_eq!(reading.plan.as_deref(), Some("Pro"));
        assert_eq!(reading.windows[0].label, MONTHLY);
        assert!((reading.windows[0].used_percent - 25.0).abs() < 1e-6);
    }
}
