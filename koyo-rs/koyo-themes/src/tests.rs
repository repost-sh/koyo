use super::ui::{contrast, mix};
use super::{ALL, Theme};

#[test]
fn every_variant_the_site_tags_is_a_theme_with_a_name_of_its_own() {
    assert_eq!(Theme::all(true).count(), 82);
    assert_eq!(Theme::all(false).count(), 37);
    let mut ids: Vec<_> = ALL.iter().map(|theme| theme.id).collect();
    let mut names: Vec<_> = ALL.iter().map(|theme| theme.name).collect();
    ids.sort_unstable();
    ids.dedup();
    names.sort_unstable();
    names.dedup();
    assert_eq!((ids.len(), names.len()), (ALL.len(), ALL.len()));
}

#[test]
fn koyo_starts_on_andromeda_and_kanso_pearl_as_their_authors_draw_them() {
    let dark = Theme::default_for(true);
    assert_eq!((dark.name, dark.dark), ("Andromeda", true));
    assert_eq!(dark.colors.background, [0x23, 0x26, 0x2e]);
    assert_eq!(dark.colors.foreground, [0xd5, 0xce, 0xd9]);
    assert_eq!(dark.colors.selection_background, [0x3d, 0x43, 0x52]);
    assert_eq!(dark.colors.accent, [0x00, 0xe8, 0xc6]);
    assert_eq!(dark.colors.palette[1], [0xee, 0x5d, 0x43]);
    assert_eq!(dark.colors.palette[15], [0xe5, 0xe5, 0xe5]);
    let light = Theme::default_for(false);
    assert_eq!((light.name, light.dark), ("Kanso Pearl", false));
    assert_eq!(light.colors.background, [0xf2, 0xf1, 0xef]);
    assert_eq!(light.colors.accent, [0x4d, 0x69, 0x9b]);
    assert_eq!(light.colors.palette[10], [0x6e, 0x91, 0x5f]);
    assert_eq!(Theme::find("ayu-mirage").map(|theme| theme.name), Some("Ayu Mirage"));
    assert_eq!(Theme::find("dracula-default").map(|theme| theme.name), Some("Dracula"));
}

#[test]
fn the_interface_stands_on_the_themes_ground_in_its_text_and_accent() {
    for theme in &ALL {
        let ui = theme.ui();
        assert_eq!(ui.canvas, theme.colors.background, "{}", theme.id);
        assert_eq!(ui.text, theme.colors.foreground, "{}", theme.id);
        assert_eq!(ui.accent, theme.colors.accent, "{}", theme.id);
        assert_eq!(ui.removed, theme.colors.palette[1], "{}", theme.id);
        assert_eq!(ui.added, theme.colors.palette[2], "{}", theme.id);
        assert_eq!((ui.working, ui.waiting), (theme.colors.accent, theme.colors.accent), "{}", theme.id);
    }
    let andromeda = Theme::default_for(true).ui();
    assert_eq!(andromeda.on_accent, andromeda.canvas, "dark ground on Andromeda's teal");
}

#[test]
fn a_sent_messages_bubble_takes_as_much_accent_as_its_words_read_on() {
    let bubble = |id| Theme::find(id).unwrap().ui().bubble;
    let half = |id| {
        let colors = Theme::find(id).unwrap().colors;
        mix(colors.background, colors.accent, 0.5)
    };
    assert_eq!(bubble("kanso-pearl"), half("kanso-pearl"), "dark words on a pale accent");
    assert_ne!(bubble("nordic-default"), half("nordic-default"), "pale words on a pale accent");
    for theme in &ALL {
        let (colors, fill) = (theme.colors, theme.ui().bubble);
        let faintest = mix(colors.background, colors.accent, 0.2);
        let reads = contrast(fill, colors.foreground) >= 4.5;
        assert!(reads || fill == faintest, "{}", theme.id);
    }
}

#[test]
fn every_theme_is_credited_and_every_credit_carries_its_licence() {
    use super::CREDITS;
    for theme in &ALL {
        assert!(CREDITS.iter().any(|credit| credit.key == theme.credit), "{}", theme.id);
    }
    for credit in &CREDITS {
        assert!(credit.themes().next().is_some(), "{} credits no theme", credit.key);
        assert!(credit.repo.starts_with("https://github.com/"), "{}", credit.key);
        assert!(!credit.text.trim().is_empty(), "{} has no licence text", credit.key);
    }
    let tokyo = CREDITS.iter().find(|credit| credit.key == "tokyo-night").unwrap();
    assert_eq!(tokyo.licence, "Apache-2.0");
    assert!(tokyo.text.contains("Apache License"));
}
