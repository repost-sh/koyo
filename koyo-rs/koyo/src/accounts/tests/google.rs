//! Passive `agy` `statusLine` quota ingestion, manual `Provider::Google` account switching,
//! native ACP quota ingestion (`#1968`), and strict isolation from Claude's `Auto-switch`.

use std::path::Path;

use gpui_kit::{Modifiers, TestAppContext, VisualTestContext};
use koyo_accounts::paths::CLAUDE_CODE_KEYCHAIN_SERVICE;
use koyo_agent::protocol::ids::Time;
use koyo_agent::protocol::limits::{AccountLimits, LimitStatus, LimitWindow, LimitWindowName};
use serde_json::{Value, json};

use super::super::google::{GooglePaths, GoogleUsageCache};
use super::super::google_statusline::{
    is_statusline_enabled, parse_statusline_payload, record_statusline_payload,
    set_statusline_enabled,
};
use super::super::model::{Bar, FIVE_HOURS, FIVE_HOURS_S, Provider, WEEKLY};
use super::{USAGE, on, open_panel, two_kept, usage};
use crate::accounts::{active_antigravity_profile, limits_heard};
use crate::blocking::in_test;
use crate::kept_file;
use crate::settings;
use crate::test_support::scratch;

fn google_paths(name: &str) -> GooglePaths {
    let root = scratch(name);
    let mut paths = GooglePaths::from_data_dir(&root);
    paths.agy_settings = Some(root.join("agy-settings.json"));
    paths
}

#[test]
fn statusline_payload_ingests_windows_and_writes_usage_cache_atomically() {
    let root = scratch("google-statusline-parse");
    let usage_path = root.join("google-usage.json");
    let payload = json!({
        "email": "Dev@Example.com",
        "plan_tier": "Google AI Ultra",
        "quota": {
            "gemini-weekly": { "remaining_fraction": 0.65, "reset_time": "2099-01-08T00:00:00Z" },
            "gemini-5h": { "remaining_fraction": 0.20, "reset_time": "2099-01-01T15:00:00Z" },
            "3p-weekly": { "remaining_fraction": 0.90, "reset_time": "2099-01-08T00:00:00Z" }
        }
    });
    let raw = serde_json::to_vec(&payload).unwrap();
    let (key, reading) = parse_statusline_payload(&raw, 1_800_000_000.).unwrap();
    assert_eq!(key, "dev@example.com");
    assert_eq!(reading.plan_tier.as_deref(), Some("Google AI Ultra"));
    assert_eq!(reading.windows.len(), 3);
    assert_eq!(reading.windows[0].label, WEEKLY);
    assert!((reading.windows[0].used_percent - 35.0).abs() < 1e-6);
    assert_eq!(reading.windows[1].label, FIVE_HOURS);
    assert!((reading.windows[1].used_percent - 80.0).abs() < 1e-6);

    let updated = in_test(|may| record_statusline_payload(&raw, &usage_path, 1_800_000_000., may));
    assert!(updated);
    let skipped = in_test(|may| record_statusline_payload(&raw, &usage_path, 1_800_000_010., may));
    assert!(!skipped, "unchanged reading within freshness window skips rewrite");
    let saved: GoogleUsageCache = in_test(|may| kept_file::read(&usage_path, may)).unwrap();
    assert!(saved.accounts.contains_key("dev@example.com"));
}

#[test]
fn statusline_toggle_preserves_and_restores_prior_user_statusline() {
    let root = scratch("google-statusline-toggle");
    let settings_path = root.join("settings.json");
    let chain_path = root.join("chain.json");
    let prior = json!({
        "theme": "dark",
        "statusLine": { "command": "my-custom-status", "stack_with_default": false }
    });
    std::fs::write(&settings_path, serde_json::to_vec(&prior).unwrap()).unwrap();

    in_test(|may| {
        assert!(!is_statusline_enabled(&settings_path, may));
        set_statusline_enabled(
            true,
            Some(Path::new("/Applications/Koyo.app/Contents/MacOS/koyo")),
            &settings_path,
            &chain_path,
            may,
        )
        .unwrap();
        assert!(is_statusline_enabled(&settings_path, may));
    });

    let enabled_json: Value =
        serde_json::from_slice(&std::fs::read(&settings_path).unwrap()).unwrap();
    assert_eq!(enabled_json["theme"], "dark");
    assert_eq!(enabled_json["statusLine"]["stack_with_default"], true);
    assert!(
        enabled_json["statusLine"]["command"]
            .as_str()
            .unwrap()
            .contains("antigravity-statusline")
    );

    in_test(|may| {
        set_statusline_enabled(false, None, &settings_path, &chain_path, may).unwrap();
        assert!(!is_statusline_enabled(&settings_path, may));
    });

    let restored: Value = serde_json::from_slice(&std::fs::read(&settings_path).unwrap()).unwrap();
    assert_eq!(restored["statusLine"], prior["statusLine"]);
    assert!(!chain_path.exists());
}

#[test]
fn five_hour_bar_rolls_forward_by_five_hours_after_reset() {
    let now = 1_800_000_000.;
    let bar = Bar {
        label: "3P 5h".into(),
        percent: Some(75.),
        resets_at: Some(now - 60.),
        pace: None,
        period_s: FIVE_HOURS_S,
    };
    let rolled = bar.as_of(now);
    assert_eq!(rolled.percent, Some(0.));
    assert_eq!(rolled.resets_at, Some(now - 60. + FIVE_HOURS_S));
}

#[gpui_kit::test]
fn google_accounts_render_under_google_mark_switch_manually_and_receive_native_limits(
    cx: &mut TestAppContext,
) {
    let sandbox = two_kept();
    let paths = google_paths("google-manual-switch");
    let payload = json!({
        "email": "personal@gmail.com",
        "plan_tier": "Google AI Pro",
        "quota": {
            "gemini-weekly": { "remaining_fraction": 0.70, "reset_time": "2099-01-08T00:00:00Z" },
            "gemini-5h": { "remaining_fraction": 0.50, "reset_time": "2099-01-01T15:00:00Z" }
        }
    });
    in_test(|may| {
        record_statusline_payload(&serde_json::to_vec(&payload).unwrap(), &paths.usage, 1_800_000_000., may)
    });

    let accounts = on(&sandbox, cx);
    accounts.update(cx, |accounts, cx| accounts.start_google(paths.clone(), cx));
    cx.run_until_parked();

    accounts.read_with(cx, |accounts, _| {
        let google_rows: Vec<_> = accounts
            .view
            .rows
            .iter()
            .filter(|row| row.provider == Provider::Google)
            .collect();
        assert_eq!(google_rows.len(), 1);
        assert_eq!(google_rows[0].email.as_ref(), "personal@gmail.com");
        assert_eq!(google_rows[0].plan.as_deref(), Some("Google AI Pro"));
        assert!(google_rows[0].active);
        assert_eq!(google_rows[0].bars.len(), 2);
    });
    assert_eq!(cx.read(active_antigravity_profile), None);

    let (work, work_dir) = accounts
        .update(cx, crate::accounts::Accounts::add_google_account)
        .unwrap();
    cx.run_until_parked();
    let active = cx.read(active_antigravity_profile).unwrap();
    assert_eq!(active.id, work.id);
    assert_eq!(active.dir, work_dir.to_string_lossy());

    let parent = open_panel(&accounts, cx);
    let menu = cx
        .windows()
        .into_iter()
        .find(|each| *each != parent)
        .unwrap();
    let visual = &mut VisualTestContext::from_window(menu, cx);
    visual.run_until_parked();
    assert!(visual.debug_bounds("accounts-mark-Anthropic").is_some());
    assert!(visual.debug_bounds("accounts-mark-Google").is_some());

    let personal = visual.debug_bounds("accounts-row-personal@gmail.com").unwrap();
    visual.simulate_click(personal.center(), Modifiers::none());
    visual.run_until_parked();
    assert_eq!(visual.read(active_antigravity_profile), None);

    let native_limits = AccountLimits {
        provider: "antigravity".into(),
        status: LimitStatus::AllowedWarning,
        window: Some(LimitWindowName::FiveHour),
        utilization: Some(0.85),
        resets_at: Some(Time("2099-01-01T18:00:00Z".into())),
        five_hour: Some(LimitWindow {
            utilization: 0.85,
            resets_at: Time("2099-01-01T18:00:00Z".into()),
            status: Some(LimitStatus::AllowedWarning),
        }),
        seven_day: Some(LimitWindow {
            utilization: 0.42,
            resets_at: Time("2099-01-08T00:00:00Z".into()),
            status: Some(LimitStatus::Allowed),
        }),
        seven_day_overage_included: None,
    };
    visual.update(|_, cx| limits_heard(&native_limits, cx));
    visual.run_until_parked();
    accounts.read_with(visual, |accounts, _| {
        let row = accounts.view.active_for(Provider::Google).unwrap();
        assert_eq!(row.bars[0].label.as_ref(), WEEKLY);
        assert_eq!(row.bars[0].percent, Some(42.));
        assert_eq!(row.bars[1].label.as_ref(), FIVE_HOURS);
        assert_eq!(row.bars[1].percent, Some(85.));
    });
}

#[gpui_kit::test]
fn claude_auto_switch_never_switches_or_touches_google_accounts(cx: &mut TestAppContext) {
    let sandbox = two_kept();
    sandbox.http.queue_json(USAGE, 200, &usage(95.));
    sandbox.http.queue_json(USAGE, 200, &usage(10.));
    let paths = google_paths("google-no-autoswitch");

    let accounts = on(&sandbox, cx);
    accounts.update(cx, |accounts, cx| accounts.start_google(paths, cx));
    cx.run_until_parked();
    let (work, _) = accounts
        .update(cx, crate::accounts::Accounts::add_google_account)
        .unwrap();
    cx.run_until_parked();
    assert_eq!(
        cx.read(active_antigravity_profile).map(|p| p.id),
        Some(work.id.clone())
    );

    cx.update(|cx| settings::update(cx, |settings| settings.accounts.auto_switch = true));
    cx.run_until_parked();

    accounts.read_with(cx, |accounts, _| {
        assert_eq!(
            accounts.view.active_for(Provider::Anthropic).unwrap().email.as_ref(),
            "bob@example.com"
        );
        assert_eq!(
            accounts.view.active_for(Provider::Google).unwrap().number,
            work.id
        );
    });
    assert_eq!(
        cx.read(active_antigravity_profile).map(|p| p.id),
        Some(work.id)
    );
    let live = sandbox.security.get(CLAUDE_CODE_KEYCHAIN_SERVICE, "tester");
    assert!(live.unwrap().contains("sk-ant-oat01-bob@example.com"));
}
