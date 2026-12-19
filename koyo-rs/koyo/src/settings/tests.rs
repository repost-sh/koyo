use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{AppContext as _, TestAppContext, px, size};
use koyo_agent::verbosity::{Preset, Shows, Step};

use super::file;
use super::migration::migrate;
use super::*;
use crate::blocking::in_test;
use crate::budget::{settle, wakes_a_minute};
use crate::test_support::{Blank, in_front, in_window, init_settings, scratch};

/// What the settings file at `path` holds.
fn read(path: &Path) -> Result<Settings, String> {
    in_test(|may| file::read(path, may))
}

/// The settings file at `path` looked at again, as its watch does once it changes, and what
/// it holds handed to the app (`watch.rs`).
fn look_again(path: &Path, cx: &mut TestAppContext) {
    let looked = in_test(|may| file::look(path, file::modified(path, may), may));
    cx.update(|cx| file::take_up(looked, cx));
}

/// Gives a test's settings a file in `folder` to be saved to, as the app's are: its path.
pub(crate) fn saved_in(folder: &Path, cx: &mut App) -> PathBuf {
    let file = folder.join(FILE);
    cx.global_mut::<Store>().path = Some(file.clone());
    file
}

/// Counts what the settings' observers hear, for as long as the subscription is kept.
pub(crate) fn hearing(cx: &mut TestAppContext) -> (Rc<Cell<usize>>, Subscription) {
    let heard = Rc::new(Cell::new(0));
    let counting = heard.clone();
    let observing = cx.update(|cx| observe_app(cx, move |_| counting.set(counting.get() + 1)));
    (heard, observing)
}

/// Starts the settings with a file to be saved to in the scratch folder `name`: its path.
fn started_with_file(name: &str, cx: &mut TestAppContext) -> PathBuf {
    cx.update(init_settings);
    cx.update(|cx| saved_in(&scratch(name), cx))
}

/// Writes `json` to the file at `path` as an edit made outside the app does, dated `secs` after
/// the epoch, so no two edits share a date.
fn edit(path: &Path, json: &str, secs: u64) {
    std::fs::write(path, json).unwrap();
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
        .unwrap();
}

#[test]
fn settings_survive_a_round_trip() {
    let mut settings = Settings {
        appearance: ThemePreference::Dark,
        tabs: Tabs::Sidebar,
        sidebar_width: 320.,
        branch_prefix: BranchPrefix::Custom("me".into()),
        ..Settings::default()
    };
    settings.themes.pick(koyo_themes::Theme::find("dracula-default").unwrap());
    settings.themes.pick(koyo_themes::Theme::find("solarized-light").unwrap());
    settings.themes.opacity = 0.8;
    let json = serde_json::to_vec(&settings).unwrap();
    assert_eq!(serde_json::from_slice::<Settings>(&json).unwrap(), settings);
}

#[test]
#[expect(
    clippy::float_cmp,
    reason = "a missing width is the default itself, not near it"
)]
fn missing_fields_fall_back_to_defaults() {
    let settings: Settings = serde_json::from_str(r#"{ "tabs": "Sidebar" }"#).unwrap();
    assert_eq!(settings.tabs, Tabs::Sidebar);
    assert_eq!(settings.sidebar_width, theme::SIDEBAR_WIDTH);
    assert_eq!(settings.themes, Themes::default());
    assert_eq!(settings.branch_prefix, BranchPrefix::GitHubUser);
    assert_eq!(settings.chat_activity, ChatActivity::Subtle);
}

#[gpui_kit::test]
fn edits_to_the_file_are_taken_up_while_the_app_runs(cx: &mut TestAppContext) {
    let path = started_with_file("settings-reload", cx);
    let delay = |cx: &mut TestAppContext| cx.read(|cx| get(cx).key_repeat.delay_ms);
    edit(&path, r#"{ "key_repeat": { "delay_ms": 90 } }"#, 1);
    look_again(&path, cx);
    assert_eq!(delay(cx), 90);
    edit(&path, r#"{ "key_repeat": { "delay_ms": 4"#, 2);
    look_again(&path, cx);
    assert_eq!(delay(cx), 90);
    cx.update(|cx| update(cx, |settings| settings.key_repeat.delay_ms = 120));
    edit(&path, r#"{ "key_repeat": { "delay_ms": 60 } }"#, 3);
    look_again(&path, cx);
    assert_eq!(delay(cx), 120);
}

/// What the settings' observers hear: a change made in the app, once, and not its save a moment
/// later, nor the file read again as the app wrote it; nor the file touched outside with every
/// setting as it was. An edit outside that changes a setting is taken up, and heard once.
#[gpui_kit::test]
fn observers_hear_of_a_change_once_and_not_of_its_save(cx: &mut TestAppContext) {
    let path = started_with_file("settings-heard", cx);
    let (heard, _observing) = hearing(cx);
    let delay = |cx: &mut TestAppContext| cx.read(|cx| get(cx).key_repeat.delay_ms);

    cx.update(|cx| update(cx, |settings| settings.key_repeat.delay_ms = 120));
    assert_eq!(heard.get(), 1, "the change");
    settle(cx);
    assert_eq!(read(&path).unwrap().key_repeat.delay_ms, 120, "saved");
    assert_eq!(heard.get(), 1, "the save");
    look_again(&path, cx);
    assert_eq!(heard.get(), 1, "the app's own save read again");

    let saved = std::fs::read_to_string(&path).unwrap();
    edit(&path, &saved, 1);
    look_again(&path, cx);
    assert_eq!(heard.get(), 1, "the file touched, every setting as it was");
    edit(&path, r#"{ "key_repeat": { "delay_ms": 60 } }"#, 2);
    look_again(&path, cx);
    assert_eq!(delay(cx), 60, "an edit outside is taken up");
    assert_eq!(heard.get(), 2, "and heard once");
}

/// The file is watched by a thread of its own (`watch.rs`), so nothing in the app wakes to
/// look at it, in front or behind, nor as Koyo comes in front.
#[gpui_kit::test]
fn nothing_in_the_app_wakes_to_look_at_the_file(cx: &mut TestAppContext) {
    let path = started_with_file("settings-no-wakes", cx);
    let (window, _) = in_window(size(px(400.), px(300.)), cx, |_, cx| cx.new(|_| Blank));
    in_front(window, true, cx);
    assert_eq!(wakes_a_minute(cx), 0, "in front");
    edit(&path, r#"{ "key_repeat": { "delay_ms": 90 } }"#, 1);
    in_front(window, false, cx);
    assert_eq!(wakes_a_minute(cx), 0, "behind");
    in_front(window, true, cx);
    assert_eq!(wakes_a_minute(cx), 0, "come in front again");
}

/// A change still settling is written as the app quits, so it's not lost.
#[gpui_kit::test]
fn a_change_still_settling_is_saved_as_the_app_quits(cx: &mut TestAppContext) {
    let path = started_with_file("settings-quit-due", cx);
    cx.update(|cx| update(cx, |settings| settings.key_repeat.delay_ms = 120));
    cx.quit();
    assert_eq!(read(&path).unwrap().key_repeat.delay_ms, 120);
}

/// A save made already is not written again as the app quits: the file stays as it was left,
/// whoever edited it since.
#[gpui_kit::test]
fn a_save_made_is_not_written_again_as_the_app_quits(cx: &mut TestAppContext) {
    let path = started_with_file("settings-quit-saved", cx);
    cx.update(|cx| update(cx, |settings| settings.key_repeat.delay_ms = 120));
    settle(cx);
    std::fs::write(&path, "left as it was").unwrap();
    cx.quit();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "left as it was");
}

#[test]
fn a_file_with_retired_keys_reads_without_them() {
    let path = scratch("settings-migrate").join(FILE);
    let old = r#"{
        "layout": "Arc",
        "tabs": "Sidebar",
        "project_looks": [{
            "project": { "kind": "minted", "id": "/src/app" },
            "name": "App", "icon": "/app.png", "collapsed": ["/src/app"], "folded": true
        }],
        "project_scripts": [{
            "project": { "kind": "minted", "id": "/src/app" },
            "scripts": [{ "name": "Dev", "command": "npm run dev" }]
        }],
        "projects": ["/src/app"],
        "worktrees_dir": "/work",
        "files_width": 280,
        "native_pages": true,
        "chat_details": { "open": false, "width": 320.0, "height": 400.0, "editor": "Cursor",
            "hidden": ["OpenIn", "Scripts"] },
        "key_repeat": {
            "delay_ms": 200,
            "start_per_frame": 0.8,
            "accelerate_after_ms": 500,
            "full_speed_after_ms": 1500,
            "most_per_frame": 30.0
        }
    }"#;
    std::fs::write(&path, old).unwrap();
    let mut value = serde_json::from_str(old).unwrap();
    migrate(&mut value);
    assert!(value.get("layout").is_none(), "one layout now");
    let key = serde_json::json!({ "kind": "minted", "id": "/src/app" });
    let look = serde_json::json!([{ "project": key, "folded": true }]);
    assert_eq!(value["project_looks"], look, "with no name, picture or collapsed tabs");
    assert!(value.get("files_width").is_none());
    assert!(value.get("native_pages").is_none());
    assert!(value.get("projects").is_none(), "the host's, carried into its store at launch");
    assert!(value.get("worktrees_dir").is_none(), "the host's setting");
    let details = serde_json::json!({ "open": false, "width": 320.0, "hidden": ["Scripts"] });
    assert_eq!(value["chat_details"], details, "no height of its own, and no editor to open in");
    assert_eq!(value["key_repeat"], serde_json::json!({ "delay_ms": 200 }));
    let settings = read(&path).unwrap();
    assert_eq!(settings.tabs, Tabs::Sidebar);
    let app = crate::place::Seat::here("/src/app").stand_in_key();
    assert!(settings.is_folded(&app), "by its project's key");
    assert_eq!(settings.project_scripts.of(&app)[0].command, "npm run dev");
    let repeat = KeyRepeat {
        delay_ms: 200,
        ..KeyRepeat::default()
    };
    assert_eq!(settings.key_repeat, repeat);
}

/// A file the build with an editor and a changes panel of Koyo's own wrote, their settings and
/// the language servers' among the rest, reads with the rest as it was, and saves without them.
#[test]
#[expect(clippy::float_cmp, reason = "a width read back is the number written")]
fn a_file_with_the_editors_settings_reads_with_the_rest_and_saves_without_them() {
    let path = scratch("settings-editor-keys").join(FILE);
    let old = r#"{
        "appearance": "Dark",
        "sidebar_width": 300.0,
        "changes_files_width": 360.0,
        "files_tree_width": 280.0,
        "preview_files": false,
        "save_scope": "All",
        "markdown_opens_as": "Code",
        "inlay_hints": false,
        "semantic_colouring": false,
        "most_language_servers": 2,
        "stop_idle_language_servers": true,
        "language_servers": {
            "pyrefly": { "enabled": true, "off_in": [] },
            "rust-analyzer": { "enabled": false, "off_in": [] },
            "typescript": { "enabled": true, "off_in": ["/src/app"] }
        },
        "fonts": { "interface": null, "code": "JetBrains Mono", "chat_text_size": 14.0 },
        "chat_backdrop": {
            "on": true,
            "surfaces": {
                "chat": true,
                "explorer": false,
                "files": true,
                "diff": false,
                "terminal": true,
                "devices": true
            }
        },
        "projects": ["/src/app"],
        "worktrees_dir": "/work"
    }"#;
    std::fs::write(&path, old).unwrap();
    let settings = read(&path).unwrap();
    assert_eq!(settings.appearance, ThemePreference::Dark);
    assert_eq!(settings.sidebar_width, 300.);
    assert_eq!(settings.fonts.code.as_deref(), Some("JetBrains Mono"));
    assert!(settings.chat_backdrop.on);
    assert!(settings.chat_backdrop.shows(Surface::Files));
    let saved = serde_json::to_value(&settings).unwrap();
    let editors = ["files_tree_width", "preview_files", "save_scope", "markdown_opens_as"];
    let languages = ["inlay_hints", "semantic_colouring", "most_language_servers"];
    let servers = ["stop_idle_language_servers", "language_servers", "changes_files_width"];
    for gone in editors.into_iter().chain(languages).chain(servers) {
        assert!(saved.get(gone).is_none(), "{gone} isn't saved again");
    }
    for gone in ["diff", "explorer"] {
        assert!(saved["chat_backdrop"]["surfaces"].get(gone).is_none(), "{gone} isn't saved");
    }
}

/// A file from a build that drew the window in gradient glass, the window's and each space's,
/// reads with Koyo's own themes, each space as it was but for its glass, and saves without any.
#[test]
fn a_file_with_gradient_glass_reads_with_koyos_themes_and_saves_without_it() {
    let path = scratch("settings-gradient-glass").join(FILE);
    let glass = serde_json::json!({
        "dots": [{ "x": 300., "y": 120. }],
        "kind": "Free",
        "harmony": "Floating",
        "lightness": 50.,
        "opacity": 0.9,
        "texture": 0.25
    });
    let old = serde_json::json!({
        "light_theme": glass,
        "dark_theme": glass,
        "spaces": [
            { "id": 1, "name": "Work", "light_theme": glass, "dark_theme": glass },
            { "id": 2, "name": "Side projects", "dark_theme": glass }
        ],
        "space": 1
    });
    let glassy = |value: &serde_json::Value| {
        let spaces = value["spaces"].as_array().unwrap();
        (std::iter::once(value).chain(spaces))
            .any(|object| object.get("light_theme").is_some() || object.get("dark_theme").is_some())
    };
    let mut value = old.clone();
    migrate(&mut value);
    assert!(!glassy(&value), "{value}");
    assert_eq!(value["spaces"][1]["name"], "Side projects");

    std::fs::write(&path, old.to_string()).unwrap();
    let settings = read(&path).unwrap();
    let names: Vec<_> = (settings.spaces.iter()).map(|space| space.name.as_str()).collect();
    assert_eq!(names, ["Work", "Side projects"]);
    assert_eq!(settings.space, 1);
    assert_eq!(settings.themes, Themes::default());
    let saved = serde_json::to_value(&settings).unwrap();
    assert!(!glassy(&saved), "{saved}");
}

#[test]
fn what_work_showed_becomes_the_verbosity_that_shows_as_much() {
    for (work, preset) in [
        ("Turns", Preset::Quiet),
        ("Steps", Preset::Normal),
        ("Everything", Preset::Verbose),
    ] {
        let mut value = serde_json::json!({ "chat_work": work });
        migrate(&mut value);
        assert!(value.get("chat_work").is_none());
        let settings: Settings = serde_json::from_value(value).unwrap();
        assert_eq!(settings.chat_verbosity, preset.verbosity(), "{work}");
    }
    let chosen = Preset::Quiet.verbosity().with(Step::Thinking, Shows::All);
    let mut value = serde_json::json!({ "chat_work": "Everything", "chat_verbosity": chosen });
    migrate(&mut value);
    let settings: Settings = serde_json::from_value(value).unwrap();
    assert_eq!(settings.chat_verbosity, chosen, "what's chosen since stays");
}

#[test]
fn a_chat_text_size_picked_before_sizes_came_down_a_notch_keeps_its_place_on_the_slider() {
    for (old, new) in [(13., 11.), (16., 14.), (18., 15.), (22., 18.), (40., 18.)] {
        let mut value = serde_json::json!({ "fonts": { "chat_size": old, "code": "Menlo" } });
        migrate(&mut value);
        let settings: Settings = serde_json::from_value(value).unwrap();
        assert_eq!(
            settings.fonts.chat_size().to_bits(),
            f32::to_bits(new),
            "{old}"
        );
        assert_eq!(settings.fonts.code.as_deref(), Some("Menlo"));
    }
    let mut value = serde_json::json!({ "fonts": { "chat_text_size": 12. } });
    migrate(&mut value);
    let settings: Settings = serde_json::from_value(value).unwrap();
    assert_eq!(
        settings.fonts.chat_size().to_bits(),
        12_f32.to_bits(),
        "a new size stays"
    );
}

#[test]
fn the_glass_and_the_windows_blur_picked_before_are_dropped() {
    let path = scratch("settings-sidebar-glass").join(FILE);
    let old = serde_json::json!({
        "tabs": "Sidebar",
        "card_glass": 1.,
        "glass_blur": 0.75,
        "sidebar_glass": 0.25,
    });
    std::fs::write(&path, old.to_string()).unwrap();
    let settings = read(&path).unwrap();
    let json = serde_json::to_value(&settings).unwrap();
    assert_eq!(settings.tabs, Tabs::Sidebar);
    for gone in ["card_glass", "glass_blur", "sidebar_glass"] {
        assert!(json.get(gone).is_none(), "{gone}");
    }
}

#[test]
fn the_sidebars_blur_and_its_wallpaper_picked_before_are_dropped_and_the_rest_stays() {
    let mut old = serde_json::json!({
        "sidebar_width": 300.,
        "sidebar_blur": 1.,
        "chat_backdrop": { "surfaces": { "chat": false, "sidebar": true } },
    });
    let path = scratch("settings-sidebar-blur").join(FILE);
    std::fs::write(&path, old.to_string()).unwrap();
    let settings = read(&path).unwrap();
    assert_eq!(settings.sidebar_width.to_bits(), 300_f32.to_bits());
    assert!(!settings.chat_backdrop.surfaces.chat);
    migrate(&mut old);
    let kept = serde_json::json!({
        "sidebar_width": 300.,
        "chat_backdrop": { "surfaces": { "chat": false } },
    });
    assert_eq!(old, kept);
    let saved = serde_json::to_value(&settings).unwrap();
    assert!(saved.get("sidebar_blur").is_none());
    assert!(saved["chat_backdrop"]["surfaces"].get("sidebar").is_none());
}

#[test]
fn what_the_composer_shows_while_a_chat_works_is_kept() {
    for activity in ChatActivity::ALL {
        let settings = Settings {
            chat_activity: activity,
            ..Settings::default()
        };
        let json = serde_json::to_value(&settings).unwrap();
        assert_eq!(json["chat_activity"], format!("{activity:?}"));
        assert_eq!(serde_json::from_value::<Settings>(json).unwrap(), settings);
    }
    let off: Settings = serde_json::from_str(r#"{ "chat_activity": "Off" }"#).unwrap();
    assert_eq!(off.chat_activity, ChatActivity::Off);
}

#[test]
fn prompts_float_until_a_person_turns_it_off_which_is_kept() {
    assert!(Settings::default().floating_prompts, "on by default");
    let missing: Settings = serde_json::from_str("{}").unwrap();
    assert!(
        missing.floating_prompts,
        "a file from before has them float"
    );
    let off = Settings {
        floating_prompts: false,
        ..Settings::default()
    };
    let json = serde_json::to_value(&off).unwrap();
    assert_eq!(json["floating_prompts"], false);
    assert_eq!(serde_json::from_value::<Settings>(json).unwrap(), off);
}

#[test]
fn chats_keep_a_plan_until_a_person_turns_it_off_which_is_kept() {
    assert!(Settings::default().chat_progress, "on by default");
    let missing: Settings = serde_json::from_str("{}").unwrap();
    assert!(missing.chat_progress, "a file from before keeps one");
    let off = Settings {
        chat_progress: false,
        ..Settings::default()
    };
    let json = serde_json::to_value(&off).unwrap();
    assert_eq!(json["chat_progress"], false);
    assert_eq!(serde_json::from_value::<Settings>(json).unwrap(), off);
}

#[test]
fn the_pinned_tabs_zone_shows_until_a_person_puts_it_away_which_is_kept() {
    assert!(!Settings::default().pinned_zone_dismissed, "shown at first");
    let missing: Settings = serde_json::from_str("{}").unwrap();
    assert!(
        !missing.pinned_zone_dismissed,
        "a file from before shows it"
    );
    let away = Settings {
        pinned_zone_dismissed: true,
        ..Settings::default()
    };
    let json = serde_json::to_value(&away).unwrap();
    assert_eq!(json["pinned_zone_dismissed"], true);
    assert_eq!(serde_json::from_value::<Settings>(json).unwrap(), away);
}

#[test]
fn loose_pages_are_shared_until_a_person_keeps_them_per_space_which_is_kept() {
    use super::LoosePages;
    let missing: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(
        missing.loose_pages,
        LoosePages::Shared,
        "a file without the key"
    );
    let stored: Settings = serde_json::from_str(r#"{"loose_pages": "PerSpace"}"#).unwrap();
    assert_eq!(stored.loose_pages, LoosePages::PerSpace, "a stored choice wins");
    let per_space = Settings {
        loose_pages: LoosePages::PerSpace,
        ..Settings::default()
    };
    let json = serde_json::to_value(&per_space).unwrap();
    assert_eq!(json["loose_pages"], "PerSpace");
    assert_eq!(serde_json::from_value::<Settings>(json).unwrap(), per_space);
}

#[test]
fn the_search_engine_is_google_until_a_person_picks_another_which_is_kept() {
    use crate::browser::SearchEngine;
    let missing: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(missing.search_engine, SearchEngine::Google, "a file from before");
    for engine in SearchEngine::ALL {
        let picked = Settings {
            search_engine: engine,
            ..Settings::default()
        };
        let json = serde_json::to_value(&picked).unwrap();
        assert_eq!(json["search_engine"], format!("{engine:?}"));
        assert_eq!(serde_json::from_value::<Settings>(json).unwrap(), picked);
    }
}
