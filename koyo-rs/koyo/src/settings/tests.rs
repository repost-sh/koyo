use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{AppContext as _, TestAppContext, px, size};

use super::file;
use super::*;
use crate::blocking::in_test;
use crate::budget::{settle, wakes_a_minute};
use crate::test_support::{Blank, in_front, in_window, init_settings, scratch};

mod migrated;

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
