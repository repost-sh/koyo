//! Settings files written by older builds, brought to what the app has now
//! (`migration.rs`): keys it no longer has dropped, and a few read as what they meant.

use koyo_agent::verbosity::{Preset, Shows, Step};

use super::read;
use crate::key_repeat::KeyRepeat;
use crate::settings::migration::migrate;
use crate::settings::{FILE, Settings, Tabs, ThemePreference, Themes};
use crate::test_support::scratch;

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
        "projects": ["/src/app"],
        "worktrees_dir": "/work"
    }"#;
    std::fs::write(&path, old).unwrap();
    let settings = read(&path).unwrap();
    assert_eq!(settings.appearance, ThemePreference::Dark);
    assert_eq!(settings.sidebar_width, 300.);
    assert_eq!(settings.fonts.code.as_deref(), Some("JetBrains Mono"));
    let saved = serde_json::to_value(&settings).unwrap();
    let editors = ["files_tree_width", "preview_files", "save_scope", "markdown_opens_as"];
    let languages = ["inlay_hints", "semantic_colouring", "most_language_servers"];
    let servers = ["stop_idle_language_servers", "language_servers", "changes_files_width"];
    for gone in editors.into_iter().chain(languages).chain(servers) {
        assert!(saved.get(gone).is_none(), "{gone} isn't saved again");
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
    let names: Vec<_> = (settings.spaces.iter())
        .map(|space| space.name.as_str())
        .collect();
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
        assert_eq!(settings.fonts.chat_size().to_bits(), f32::to_bits(new), "{old}");
        assert_eq!(settings.fonts.code.as_deref(), Some("Menlo"));
    }
    let mut value = serde_json::json!({ "fonts": { "chat_text_size": 12. } });
    migrate(&mut value);
    let settings: Settings = serde_json::from_value(value).unwrap();
    assert_eq!(settings.fonts.chat_size().to_bits(), 12_f32.to_bits(), "a new size stays");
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

/// A file from a build that drew the window see-through, a wallpaper behind the panes and
/// transitions from blurred reads with none of them, and saves without any: the window's
/// transparency, the sidebar's blur, the wallpaper and every option it had, and the blur on
/// transitions and how far it went. How long a page coming back fades in, and the themes picked,
/// stay.
#[test]
fn the_windows_transparency_its_wallpaper_and_its_blurs_picked_before_are_dropped() {
    let backdrop = serde_json::json!({
        "on": true,
        "surfaces": { "chat": false, "sidebar": true, "files": true, "devices": true },
        "opacity": 0.24,
        "fade": true,
        "quality": "Full",
    });
    let mut old = serde_json::json!({
        "sidebar_width": 300.,
        "sidebar_blur": 1.,
        "themes": { "dark": "dracula-default", "opacity": 0.5 },
        "chat_backdrop": backdrop,
        "blur_transitions": false,
        "focus_blur_pt": 20.,
        "focus_fade_ms": 400,
    });
    let path = scratch("settings-see-through").join(FILE);
    std::fs::write(&path, old.to_string()).unwrap();
    let settings = read(&path).unwrap();
    assert_eq!(settings.sidebar_width.to_bits(), 300_f32.to_bits());
    assert_eq!(settings.themes.dark, "dracula-default");
    assert_eq!(settings.focus_fade_ms, 400);
    migrate(&mut old);
    let kept = serde_json::json!({
        "sidebar_width": 300.,
        "themes": { "dark": "dracula-default" },
        "focus_fade_ms": 400,
    });
    assert_eq!(old, kept);
    let saved = serde_json::to_value(&settings).unwrap();
    for gone in ["sidebar_blur", "chat_backdrop", "blur_transitions", "focus_blur_pt"] {
        assert!(saved.get(gone).is_none(), "{gone} isn't saved again");
    }
    assert!(saved["themes"].get("opacity").is_none(), "the transparency isn't saved again");
}
