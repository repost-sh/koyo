//! ⌃⇥ across the window (`docs/tab-switcher.md`): the tabs looked at last, whichever project,
//! space or loose page they're in, and the one picked shown where it is.

use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};

use super::{chat, shown, sidebar_shell};
use crate::model::Win;
use crate::model::tests::loose;
use crate::place::Seat;
use crate::settings::{self, LoosePages};
use crate::shell::{Shared, Shell};
use crate::test_support::let_go_of_modifiers;
use crate::test_support::{draw, press};

/// The title of the tab the panes show, whether it's a loose page, and the space shown.
fn showing(shell: &Entity<Shell>, cx: &TestAppContext) -> (String, bool, usize) {
    cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        let title = (workspace.tab_shown(Win::Main)).map(|tab| tab.first().title.to_string());
        let loose = workspace.loose_shown(Win::Main).is_some();
        (title.unwrap_or_default(), loose, settings::get(cx).space)
    })
}

/// ⌃⇥ pressed `times`, then ⌃ let go.
fn switch(window: AnyWindowHandle, times: usize, cx: &mut TestAppContext) {
    for _ in 0..times {
        press(window, "ctrl-tab", cx);
    }
    let_go_of_modifiers(window, cx);
    draw(window, cx);
}

#[gpui_kit::test]
fn ctrl_tab_goes_back_across_projects_spaces_and_loose_pages(cx: &mut TestAppContext) {
    let (window, shell, roots) = sidebar_shell(&["switch-app", "switch-site"], cx);
    cx.update(|cx| {
        settings::update(cx, |settings| {
            settings.loose_pages = LoosePages::PerSpace;
            let to = settings.add_space();
            settings.move_project(&Seat::here(&roots[1]).stand_in_key(), to);
        });
    });
    let change =
        |cx: &mut TestAppContext,
         change: &dyn Fn(&mut Shared, Win, &mut gpui_kit::Context<Shared>)| {
            shell.update(cx, |shell, cx| {
                let by = shell.win;
                shell.shared.update(cx, |shared, cx| {
                    change(shared, by, cx);
                    cx.notify();
                });
            });
            draw(window, cx);
        };
    change(cx, &|shared, by, _| {
        shared.workspace.push_tab(by, chat("App chat"));
    });
    change(cx, &|shared, _, cx| shared.show_space(1, cx));
    change(cx, &|shared, by, _| {
        shared.workspace.push_tab(by, chat("Site chat"));
    });
    change(cx, &|shared, _, _| {
        shared
            .workspace
            .add_loose(Win::Main, loose("Notes"), 0, true);
    });
    change(cx, &|shared, _, cx| shared.show_space(0, cx));
    assert_eq!(showing(&shell, cx), ("App chat".into(), false, 0));

    switch(window, 1, cx);
    assert_eq!(showing(&shell, cx), ("Notes".into(), true, 1));
    switch(window, 1, cx);
    assert_eq!(showing(&shell, cx), ("App chat".into(), false, 0));
    switch(window, 2, cx);
    assert_eq!(showing(&shell, cx), ("Site chat".into(), false, 1));
    assert_eq!(shown(&shell, cx), (roots[1].clone(), 1));
}
