use super::{ALL, Theme};

#[test]
fn every_variant_the_site_tags_is_a_theme_with_a_name_of_its_own() {
    assert_eq!(Theme::all(true).count(), 78);
    assert_eq!(Theme::all(false).count(), 35);
    let mut ids: Vec<_> = ALL.iter().map(|theme| theme.id).collect();
    let mut names: Vec<_> = ALL.iter().map(|theme| theme.name).collect();
    ids.sort_unstable();
    ids.dedup();
    names.sort_unstable();
    names.dedup();
    assert_eq!((ids.len(), names.len()), (ALL.len(), ALL.len()));
}

#[test]
fn koyo_starts_on_ayu_as_the_site_draws_it() {
    let dark = Theme::default_for(true);
    assert_eq!((dark.name, dark.dark), ("Ayu Dark", true));
    assert_eq!(dark.colors.background, [0x0b, 0x0e, 0x14]);
    assert_eq!(dark.colors.foreground, [0xbf, 0xbd, 0xb6]);
    assert_eq!(dark.colors.selection_background, [0x1b, 0x3a, 0x5b]);
    assert_eq!(dark.colors.accent, [0xe6, 0xb4, 0x50]);
    assert_eq!(dark.colors.palette[1], [0xea, 0x6c, 0x73]);
    assert_eq!(dark.colors.palette[15], [0xff, 0xff, 0xff]);
    let light = Theme::default_for(false);
    assert_eq!((light.name, light.dark), ("Ayu Light", false));
    assert_eq!(light.colors.background, [0xf8, 0xf9, 0xfa]);
    assert_eq!(light.colors.accent, [0xff, 0xaa, 0x33]);
    assert_eq!(light.colors.palette[10], [0x86, 0xb3, 0x00]);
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
    let ayu = Theme::default_for(true).ui();
    assert_eq!(ayu.on_accent, ayu.canvas, "dark ground on Ayu's amber");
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
