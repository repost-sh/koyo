//! A press on a button leaves the keyboard where it was (`shell/keys.rs`): here in a terminal,
//! as in CL-B-08, where what the person typed after pressing a button went nowhere.

use gpui_kit::TestAppContext;

use super::ask_for;
use crate::model::{Content, Pane, Tab};
use crate::settings::{self, Tabs};
use crate::terminals::budget::no_daemon;
use crate::test_support::{click, draw, keyboard_in, shell_on, terminals_listed};

/// With a terminal's tab shown and typed in, the × of another tab, on the rail and in the
/// sidebar, closes that tab and leaves the keyboard in the terminal.
#[gpui_kit::test]
fn a_press_on_another_tabs_close_button_leaves_the_keyboard_in_the_terminal(
    cx: &mut TestAppContext,
) {
    let mut kept = Vec::new();
    for (name, tabs, close) in [
        ("keys-buttons-rail", Tabs::TopRail, "rail-tab-close"),
        ("keys-buttons-sidebar", Tabs::Sidebar, "sidebar-tab-close"),
    ] {
        let (window, shell, root) = shell_on(name, cx);
        cx.update(|cx| settings::update(cx, |settings| settings.tabs = tabs));
        no_daemon(&shell, cx);
        terminals_listed(&shell, &root, &[("term_keys", "zsh")], cx);
        let (terminal, other) = shell.update(cx, |shell, cx| {
            let by = shell.win;
            shell.shared.update(cx, |shared, cx| {
                let found = shared.workspace.find_pane(|pane| pane.drawn_terminal().is_some());
                let terminal = found.map(|(_, pane)| pane).expect("the terminal's tab");
                let unit = shared.workspace.branch_mut(by).expect("the checkout is selected");
                let editor = Tab::Single(Pane::of(Content::Editor(None)));
                let other = unit.open(by, usize::MAX, editor);
                cx.notify();
                (terminal, other)
            })
        });
        draw(window, cx);
        ask_for(window, &shell, terminal, cx);
        assert!(keyboard_in(window, koyo_term::CONTEXT, cx), "{tabs:?}: typing in the terminal");

        let open = |cx: &mut TestAppContext| {
            shell.read_with(cx, |shell, cx| {
                let workspace = &shell.shared.read(cx).workspace;
                workspace.branch(shell.win).map(|unit| unit.tabs().len())
            })
        };
        let before = open(cx);
        click(window, format!("{close}-{other}"), cx);
        assert_eq!(open(cx), before.map(|tabs| tabs - 1), "{tabs:?}: the other tab closed");
        kept.push((tabs, keyboard_in(window, koyo_term::CONTEXT, cx)));
    }
    assert_eq!(
        kept,
        [(Tabs::TopRail, true), (Tabs::Sidebar, true)],
        "still typing in the terminal after the ×"
    );
}
