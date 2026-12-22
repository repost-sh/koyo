//! The window has one theme for each appearance (`docs/layout.md`, Space menu and theme):
//! switching spaces never changes its colours, a theme picked in Settings → Appearance is the
//! window's whatever space shows, and the sidebar is drawn in its colours.

use gpui_kit::{AnyWindowHandle, Entity, TestAppContext, VisualTestContext};
use koyo_themes::Theme;

use super::{act, painted};
use crate::model::NewPane;
use crate::navigation::SettingsPage;
use crate::settings::{self, PickTheme, Tabs};
use crate::shell::sidebar::Look;
use crate::shell::spaces::{NewSpace, NextSpace, PreviousSpace};
use crate::shell::Shell;
use crate::test_support::{draw, shell_on};
use crate::theme::{self, UseDarkTheme, UseLightTheme};

/// A theme other than Koyo's own, for the dark appearance when `dark`, else the light.
fn other(dark: bool) -> &'static Theme {
    Theme::find(if dark { "dracula-default" } else { "solarized-light" }).unwrap()
}

/// The shell on a checkout of its own, motion reduced so a space switches at once, the window's
/// themes, light and dark, ones other than Koyo's own.
fn coloured_shell(name: &str, cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Shell>) {
    let (window, shell, _) = shell_on(name, cx);
    cx.update(|cx| cx.set_reduce_motion(true));
    cx.update(|cx| {
        settings::update(cx, |settings| {
            for dark in [false, true] {
                settings.themes.pick(other(dark));
            }
        });
    });
    draw(window, cx);
    (window, shell)
}

/// The theme the window shows, and the space shown.
fn shown(cx: &TestAppContext) -> (&'static str, usize) {
    cx.read(|cx| (theme::current(cx).id, settings::get(cx).space))
}

/// A new space, then ⌥⇧← and ⌥⇧→ between the two: the window's colours stay as they were.
#[gpui_kit::test]
fn a_space_switch_leaves_the_colours(cx: &mut TestAppContext) {
    let (window, _shell) = coloured_shell("one-theme-switch", cx);
    let (colours, _) = shown(cx);
    assert_ne!(colours, Theme::default_for(true).id, "the theme is one picked");
    act(window, NewSpace, cx);
    assert_eq!(shown(cx), (colours, 1), "the new space, in the same colours");
    act(window, PreviousSpace, cx);
    assert_eq!(shown(cx), (colours, 0));
    act(window, NextSpace, cx);
    assert_eq!(shown(cx), (colours, 1));
}

/// With a second space shown, a theme picked from Settings → Appearance's menu is the window's:
/// the first space shows it too.
#[gpui_kit::test]
fn a_theme_picked_in_appearance_is_the_windows(cx: &mut TestAppContext) {
    let (window, shell) = coloured_shell("one-theme-pick", cx);
    act(window, NewSpace, cx);
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.open_settings_page(shell.win, Some(SettingsPage::Appearance), cx);
        });
    });
    draw(window, cx);
    let (shown_now, _) = shown(cx);
    let dark = Theme::find(shown_now).unwrap().dark;
    let picked = Theme::find(if dark { "nord-default" } else { "github-light" }).unwrap();
    act(window, PickTheme(picked), cx);
    assert_eq!(shown(cx), (picked.id, 1), "the theme is picked");
    act(window, PreviousSpace, cx);
    assert_eq!(shown(cx), (picked.id, 0), "and every space shows it");
}

/// The sidebar is drawn in the theme's colours as the phone takes them, in a dark theme and in a
/// light one: a worktree's card is the theme's card, painted so under its tab's row, and its
/// hairline and muted words are the theme's.
#[gpui_kit::test]
fn the_sidebars_card_hairline_and_muted_words_are_the_themes(cx: &mut TestAppContext) {
    let (window, shell) = coloured_shell("one-theme-sidebar", cx);
    cx.update(|cx| settings::update(cx, |settings| settings.tabs = Tabs::Sidebar));
    shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            shared.workspace.new_tab(by, NewPane::Chat);
            cx.notify();
        });
    });
    for dark in [true, false] {
        if dark {
            act(window, UseDarkTheme, cx);
        } else {
            act(window, UseLightTheme, cx);
        }
        let ui = other(dark).ui();
        let (card, hairline, muted) = (
            theme::solid(ui.card),
            theme::thin(ui.hairline.rgb, ui.hairline.alpha),
            theme::thin(ui.muted.rgb, ui.muted.alpha),
        );
        let look = cx.read(Look::of);
        assert_eq!(
            (look.card, look.p.hairline, look.p.muted),
            (card, hairline, muted),
            "dark: {dark}"
        );
        let at = VisualTestContext::from_window(window, cx)
            .debug_bounds("sidebar-worktree-card")
            .unwrap_or_else(|| panic!("dark: {dark}: no worktree's card"));
        let fills: Vec<_> = (painted(at.center(), window, cx).into_iter())
            .map(|(fill, _)| fill)
            .collect();
        assert!(fills.contains(&card.into()), "dark: {dark}: {fills:?}");
    }
}
