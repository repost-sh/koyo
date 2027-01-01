//! The settings an operation reads and sets: the allowlist only, never the projects or the
//! control policy, and nothing changed by a call refused in part.

use gpui_kit::TestAppContext;
use koyo_app_api::{Command, ErrorCode};
use serde_json::json;

use super::{call, controlled, terminal};
use crate::settings::{self, AddressBar, BranchPrefix, LoosePages, Tabs};
use crate::test_support::repo;
use crate::theme::ThemePreference;

#[gpui_kit::test]
fn settings_set_changes_the_allowlisted_settings_only(cx: &mut TestAppContext) {
    let root = repo("control-settings", &[("README.md", "hi\n")]);
    let rig = controlled("control-settings", &[&root], cx);
    let agent = terminal("term_1");
    let read = call(&agent, "settings_get", json!({}), cx).unwrap();
    let keys: Vec<&str> = read
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert!(
        !keys.contains(&"projects") && !keys.contains(&"externalControl"),
        "{keys:?}"
    );
    assert_eq!(read["worktreesDir"], json!(rig.worktrees));
    assert_eq!(read["loosePages"], json!("shared"));
    let set = json!({
        "appearance": "dark",
        "loosePages": "per_space",
        "branchPrefix": { "custom": " fs " },
        "sidebarWidth": 300,
        "devtools": { "dock": "right" },
    });
    let after = call(&agent, "settings_set", set, cx).unwrap();
    assert_eq!(after["appearance"], json!("dark"));
    assert_eq!(after["branchPrefix"], json!({ "custom": "fs" }));
    assert_eq!(after["devtools"]["dock"], json!("right"));
    assert_eq!(after["loosePages"], json!("per_space"));
    cx.read(|cx| {
        let settings = settings::get(cx);
        assert_eq!(settings.appearance, ThemePreference::Dark);
        assert_eq!(settings.loose_pages, LoosePages::PerSpace);
        assert_eq!(settings.branch_prefix, BranchPrefix::Custom("fs".into()));
        assert!((settings.sidebar_width - 300.).abs() < f32::EPSILON);
    });
    let reset = call(&agent, "settings_set", json!({ "worktreesDir": null }), cx).unwrap();
    assert_eq!(reset["worktreesDir"], json!(null));
    let refused = call(
        &agent,
        "settings_set",
        json!({ "appearance": "light", "sidebarWidth": 10 }),
        cx,
    );
    assert_eq!(refused.unwrap_err().code, ErrorCode::InvalidInput);
    assert_eq!(
        cx.read(|cx| settings::get(cx).appearance),
        ThemePreference::Dark
    );
    let refused = call(
        &agent,
        "settings_set",
        json!({ "worktreesDir": "relative/dir" }),
        cx,
    );
    assert_eq!(refused.unwrap_err().code, ErrorCode::InvalidInput);
}

/// The tabs and the address bar read and move as the Layout settings do.
#[gpui_kit::test]
fn settings_set_moves_the_tabs_and_the_address_bar(cx: &mut TestAppContext) {
    let root = repo("control-placement", &[("README.md", "hi\n")]);
    let _rig = controlled("control-placement", &[&root], cx);
    let agent = terminal("term_1");
    let read = call(&agent, "settings_get", json!({}), cx).unwrap();
    let defaults = json!({ "tabs": "sidebar", "addressBar": "sidebar" });
    for (key, value) in defaults.as_object().unwrap() {
        assert_eq!(&read[key], value, "{key}");
    }
    let set = json!({ "tabs": "top_rail", "addressBar": "page" });
    let after = call(&agent, "settings_set", set.clone(), cx).unwrap();
    for (key, value) in set.as_object().unwrap() {
        assert_eq!(&after[key], value, "{key}");
    }
    let placed = cx.read(|cx| {
        let settings = settings::get(cx);
        (settings.tabs, settings.address_bar)
    });
    assert_eq!(placed, (Tabs::TopRail, AddressBar::Page));
}

#[test]
fn the_projects_and_the_policy_are_out_of_reach() {
    for input in [
        json!({ "projects": ["/somewhere"] }),
        json!({ "externalControl": { "enabled": true } }),
        json!({ "languageServers": {} }),
    ] {
        let refused = Command::parse("settings_set", input.clone()).unwrap_err();
        assert_eq!(refused.code, ErrorCode::InvalidInput, "{input}");
    }
}

/// The colour themes read and set by their ids, each only as a theme of its own appearance, and
/// nothing changed by a call that names one of the other's.
#[gpui_kit::test]
fn settings_set_picks_the_colour_themes_by_their_ids(cx: &mut TestAppContext) {
    let root = repo("control-themes", &[("README.md", "hi\n")]);
    controlled("control-themes", &[&root], cx);
    let agent = terminal("term_1");
    let read = call(&agent, "settings_get", json!({}), cx).unwrap();
    assert_eq!(
        (read["darkTheme"].clone(), read["lightTheme"].clone()),
        (json!("github-dark"), json!("kanso-pearl"))
    );
    let set = json!({ "darkTheme": "dracula-default", "lightTheme": "github-light" });
    let after = call(&agent, "settings_set", set, cx).unwrap();
    assert_eq!(after["darkTheme"], json!("dracula-default"));
    cx.read(|cx| {
        let themes = &settings::get(cx).themes;
        assert_eq!((themes.theme(true).name, themes.theme(false).name), ("Dracula", "GitHub Light"));
    });
    for refused in [
        json!({ "darkTheme": "github-light" }),
        json!({ "lightTheme": "no-such-theme", "appearance": "light" }),
    ] {
        let refused = call(&agent, "settings_set", refused, cx);
        assert_eq!(refused.unwrap_err().code, ErrorCode::InvalidInput);
    }
    cx.read(|cx| {
        let settings = settings::get(cx);
        assert_eq!(settings.themes.theme(true).id, "dracula-default");
        assert_ne!(settings.appearance, ThemePreference::Light);
    });
}
