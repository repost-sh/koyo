//! gpui-kit's own colours, which its components draw in (menus, popovers, inputs, sliders, lists):
//! the colour theme's, the light one's and the dark one's, put into the configs gpui-kit loads as
//! the appearance changes, and put there again whenever the settings pick another theme.

use std::rc::Rc;

use gpui_kit::component::{Theme, ThemeConfig};
use gpui_kit::{App, Global, Hsla, Rgba, SharedString};

use super::{Palette, palette_of};
use crate::settings;

/// The themes gpui-kit's configs were last given, by id, the dark one's first, so a change to
/// another setting repaints nothing.
#[derive(PartialEq)]
struct Applied(&'static str, &'static str);

impl Global for Applied {}

/// Gives gpui-kit the themes the settings pick, now and whenever they pick others.
pub fn follow(cx: &mut App) {
    apply(cx);
    settings::observe_app(cx, apply).detach();
}

/// Puts the themes the settings pick into gpui-kit's light and dark configs, and reloads the one
/// of the appearance on screen; the themes already in them change nothing.
fn apply(cx: &mut App) {
    let themes = &settings::get(cx).themes;
    let (dark, light) = (themes.theme(true), themes.theme(false));
    let applied = Applied(dark.id, light.id);
    if cx.try_global::<Applied>() == Some(&applied) {
        return;
    }
    cx.set_global(applied);
    let mono = super::fonts::code(cx);
    let theme = Theme::global(cx);
    let light = themed(&theme.light_theme, &palette_of(light, mono));
    let dark = themed(&theme.dark_theme, &palette_of(dark, mono));
    let mode = theme.mode;
    let theme = Theme::global_mut(cx);
    (theme.light_theme, theme.dark_theme) = (light, dark);
    Theme::change(mode, None, cx);
}

/// `config` in `palette`'s colours: its ground and text where gpui-kit draws a surface of its own,
/// the card's, as its popovers and menus float over the panes; its caret in a field typed in; and the accent wherever
/// it draws one, solid in filled controls, primary buttons and drag borders, translucent in
/// focus rings and selected text, and tinting the rows its menus, lists and tables hover over and
/// select, and drop targets.
fn themed(config: &ThemeConfig, palette: &Palette) -> Rc<ThemeConfig> {
    let mut config = config.clone();
    let colors = &mut config.colors;
    let ground = hex(palette.card);
    colors.background = Some(ground.clone());
    colors.popover = Some(ground);
    colors.foreground = Some(hex(palette.text));
    colors.caret = Some(hex(palette.caret));
    colors.popover_foreground = Some(hex(palette.text));
    colors.muted_foreground = Some(hex(palette.muted));
    colors.border = Some(hex(palette.hairline));
    colors.danger = Some(hex(palette.danger));
    let accent = palette.accent;
    let solid = hex(accent);
    colors.primary = Some(solid.clone());
    colors.primary_hover = Some(hex(Hsla {
        a: accent.a * 0.9,
        ..accent
    }));
    colors.primary_active = Some(hex(Hsla {
        l: accent.l * 0.85,
        ..accent
    }));
    colors.primary_foreground = Some(hex(palette.on_accent));
    for solid_field in [
        &mut colors.link,
        &mut colors.slider_bar,
        &mut colors.list_active_border,
        &mut colors.table_active_border,
        &mut colors.drag_border,
    ] {
        *solid_field = Some(solid.clone());
    }
    colors.ring = Some(hex(translucent(accent, RING)));
    colors.selection = Some(hex(translucent(accent, SELECTION)));
    let tint = hex(translucent(accent, TINT));
    for tinted in [
        &mut colors.accent,
        &mut colors.list_active,
        &mut colors.table_active,
        &mut colors.drop_target,
    ] {
        *tinted = Some(tint.clone());
    }
    Rc::new(config)
}

/// How much of the accent shows in a focus ring, in selected text, and in a selected or
/// hovered row or a drop target: as much as gpui-kit lets selections and rows keep.
const RING: f32 = 0.5;
const SELECTION: f32 = 0.3;
const TINT: f32 = 0.2;

fn translucent(color: Hsla, alpha: f32) -> Hsla {
    Hsla { a: alpha, ..color }
}

/// `#rrggbbaa`, as gpui-kit's theme files spell a colour.
pub fn hex(color: Hsla) -> SharedString {
    let Rgba { r, g, b, a } = color.into();
    let byte = |channel: f32| (channel.clamp(0., 1.) * 255.).round() as u8;
    let [r, g, b, a] = [r, g, b, a].map(byte);
    format!("#{r:02x}{g:02x}{b:02x}{a:02x}").into()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui_kit::component::{ActiveTheme as _, ThemeMode};
    use gpui_kit::{Hsla, Rgba, TestAppContext};

    use super::*;

    /// A colour as eight-bit channels, which is how far a theme file keeps it.
    fn bytes(color: Hsla) -> [u8; 4] {
        let Rgba { r, g, b, a } = color.into();
        [r, g, b, a].map(|channel| (channel * 255.).round() as u8)
    }

    /// A theme picked in the settings is the palette's and gpui-kit's, in its appearance, and
    /// what's already picked repaints nothing.
    #[gpui_kit::test]
    fn a_picked_theme_reaches_the_palette_and_gpui_kits_theme(cx: &mut TestAppContext) {
        let heard = Rc::new(Cell::new(0));
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::test_support::init_settings(cx);
            follow(cx);
            Theme::change(ThemeMode::Light, None, cx);
            let heard = heard.clone();
            cx.observe_global::<Theme>(move |_| heard.set(heard.get() + 1))
                .detach();
        });
        let [dracula, latte] = ["dracula-default", "catppuccin-latte"]
            .map(|id| koyo_themes::Theme::find(id).unwrap());
        cx.update(|cx| {
            settings::update(cx, |settings| {
                settings.themes.pick(dracula);
                settings.themes.pick(latte);
            });
        });
        assert!(heard.get() > 0, "nothing heard the themes change");
        let follows = |cx: &App, theme: &koyo_themes::Theme| {
            let accent = super::super::solid(theme.colors.accent);
            let kit = cx.theme();
            assert_eq!(bytes(super::super::palette(cx).accent), bytes(accent));
            assert_eq!(bytes(kit.primary), bytes(accent));
            assert_eq!(bytes(kit.slider_bar), bytes(accent));
            assert_eq!(bytes(kit.list_active), bytes(translucent(accent, TINT)));
            assert_eq!(bytes(kit.ring), bytes(translucent(accent, RING)));
            let text = super::super::solid(theme.colors.foreground);
            assert_eq!(bytes(kit.popover_foreground), bytes(text));
            let cursor = super::super::solid(theme.colors.cursor);
            assert_eq!(bytes(kit.caret), bytes(cursor));
        };
        cx.read(|cx| follows(cx, latte));
        cx.update(|cx| Theme::change(ThemeMode::Dark, None, cx));
        cx.read(|cx| follows(cx, dracula));
        let before = heard.get();
        cx.update(|cx| settings::update(cx, |settings| settings.fade_inactive_tabs = true));
        assert_eq!(heard.get(), before);
    }
}
