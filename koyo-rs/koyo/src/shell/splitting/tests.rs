//! Splitting a pane with a new one: a pane's header buttons split that pane, the keys the one the
//! person is in, and the new pane is a launcher, with the person in it.

use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};

use super::SplitDown;
use crate::shell::CloseTab;
use crate::test_support::tabs;
use crate::model::{PaneKind, SplitAxis, Tab};
use crate::shell::Shell;
use crate::test_support::{click, draw, launcher_in, press, shell_on_chat};

/// The tab shown as `(axis, first, second)` while it's a split, the pane the person is in, and
/// the kind of each of its panes.
fn shown(
    shell: &Entity<Shell>,
    cx: &TestAppContext,
) -> (Option<(SplitAxis, u64, u64)>, u64, Vec<PaneKind>) {
    shell.read_with(cx, |shell, cx| {
        let tab = (shell.shared.read(cx).workspace)
            .tab_shown(shell.win)
            .expect("a tab is shown");
        let split = match tab {
            Tab::Split(split) => Some((split.axis, split.first.first().id, split.second.current().id)),
            Tab::Single(_) => None,
        };
        let kinds = (tab.panes().iter()).map(|pane| pane.kind()).collect();
        (split, tab.current().id, kinds)
    })
}

fn split_right_of(window: AnyWindowHandle, pane: u64, cx: &mut TestAppContext) {
    draw(window, cx);
    click(window, format!("pane-split-right-{pane}"), cx);
}

/// A split has a launcher pane beside the pane split, the person in it, and what's picked in it
/// takes its place; split again, the launcher goes under the pane the person is in.
#[gpui_kit::test]
fn a_split_has_a_launcher_beside_it_whose_pick_takes_its_place_then_one_under_the_one_the_person_is_in(
    cx: &mut TestAppContext,
) {
    let (window, shell) = shell_on_chat("split-new-launcher", cx);
    let chat = shell.read_with(cx, |shell, cx| {
        (shell.shared.read(cx).workspace)
            .tab_shown(shell.win)
            .unwrap()
            .first()
            .id
    });

    split_right_of(window, chat, cx);
    let (split, current, kinds) = shown(&shell, cx);
    let Some((SplitAxis::Row, first, beside)) = split else {
        panic!("split side by side: {split:?}");
    };
    assert_eq!(first, chat, "the chat split stays first");
    assert_eq!(current, beside, "the person is in the new pane");
    assert_eq!(kinds, [PaneKind::Chat, PaneKind::Launcher]);
    assert!(launcher_in(&shell, cx).is_some(), "its launcher is made");

    press(window, "tab enter", cx);
    draw(window, cx);
    let (split, current, kinds) = shown(&shell, cx);
    let Some((SplitAxis::Row, _, chosen)) = split else {
        panic!("still side by side: {split:?}");
    };
    assert_eq!(current, chosen, "the person is in what took the launcher's place");
    assert_eq!(kinds, [PaneKind::Chat, PaneKind::Chat], "a new chat beside the one split");
    assert_eq!(tabs(&shell, cx).len(), 1, "in the split, not in a tab of its own");

    cx.dispatch_action(window, SplitDown);
    draw(window, cx);
    let (_, under, kinds) = shown(&shell, cx);
    let column = shell.read_with(cx, |shell, cx| {
        match shell.shared.read(cx).workspace.tab_shown(shell.win) {
            Some(Tab::Split(split)) => match &split.second {
                Tab::Split(inner) => {
                    Some((inner.axis, inner.first.first().id, inner.second.first().id))
                }
                Tab::Single(_) => None,
            },
            _ => None,
        }
    });
    assert_eq!(column, Some((SplitAxis::Column, chosen, under)), "under the pane the person was in");
    assert_eq!(kinds, [PaneKind::Chat, PaneKind::Chat, PaneKind::Launcher]);
}

#[gpui_kit::test]
fn close_tab_in_a_split_closes_the_pane_the_person_is_in_and_leaves_the_other(
    cx: &mut TestAppContext,
) {
    let (window, shell) = shell_on_chat("split-close-current", cx);
    let chat = shell.read_with(cx, |shell, cx| {
        (shell.shared.read(cx).workspace)
            .tab_shown(shell.win)
            .unwrap()
            .first()
            .id
    });
    split_right_of(window, chat, cx);
    let (_, beside, _) = shown(&shell, cx);
    assert_ne!(beside, chat);

    cx.dispatch_action(window, CloseTab);
    draw(window, cx);
    let (split, current, _) = shown(&shell, cx);
    assert_eq!((split, current), (None, chat), "the chat split stays, alone in its tab");
}
