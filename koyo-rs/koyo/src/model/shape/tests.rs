use koyo_agent::ids::ThreadId;

use crate::model::Win;
use crate::model::tests::{chat, workspace};
use crate::model::{ClosedFrom, ClosedTab, Content, NewPane, Pane, SplitAxis, Tab, Workspace};
use crate::place::Seat;

fn give_the_first_pane(workspace: &mut Workspace, give: impl FnOnce(&mut Pane)) {
    let tab = workspace.tab_shown_mut(Win::Main).unwrap();
    give(tab.panes_mut().remove(0));
}

#[test]
fn a_tab_opening_or_closing_changes_the_tabs_and_leaves_the_checkouts_alone() {
    let mut workspace = workspace(&[]);
    let (checkouts, tabs) = (workspace.checkouts_shape(), workspace.tabs_shape());

    workspace.new_tab(Win::Main, NewPane::Chat);
    assert_eq!(workspace.checkouts_shape(), checkouts);
    assert_ne!(workspace.tabs_shape(), tabs);

    workspace.close_tab(0, 0, 0);
    assert_eq!(workspace.checkouts_shape(), checkouts);
    assert_eq!(workspace.tabs_shape(), tabs);
}

#[test]
fn a_checkout_coming_changes_the_checkouts() {
    let before = workspace(&[]).checkouts_shape();
    assert_eq!(workspace(&[]).checkouts_shape(), before);
    assert_ne!(workspace(&["feature"]).checkouts_shape(), before);
}

#[test]
fn two_tabs_merged_into_a_split_are_not_the_shape_of_the_two() {
    let (first, second) = (chat("first"), chat("second"));
    let (mut apart, mut merged) = (workspace(&[]), workspace(&[]));
    apart.push_tab(Win::Main, first.clone());
    apart.push_tab(Win::Main, second.clone());
    merged.push_tab(Win::Main, Tab::split(SplitAxis::Row, first, second));
    assert_ne!(apart.tabs_shape(), merged.tabs_shape());
}

#[test]
fn a_pane_given_a_terminal_or_a_chat_thread_changes_the_tabs() {
    let mut workspace = workspace(&[]);
    workspace.new_tab(Win::Main, NewPane::Chat);
    let before = workspace.tabs_shape();

    give_the_first_pane(&mut workspace, |pane| {
        pane.content = Content::Chat(crate::model::ChatPane::of(
            ThreadId("thread".into()),
            "claude",
        ));
    });
    assert_ne!(workspace.tabs_shape(), before);

    let terminal = Tab::Single(crate::test_support::terminal_pane("term_1"));
    workspace.push_tab(Win::Main, terminal);
    let before_renewed = workspace.tabs_shape();
    give_the_first_pane(&mut workspace, |pane| {
        pane.content = Content::Terminal(crate::test_support::term("term_2"));
    });
    assert_ne!(workspace.tabs_shape(), before_renewed);
}

#[gpui_kit::test]
fn a_closed_tab_is_still_among_the_tabs(cx: &mut gpui_kit::TestAppContext) {
    let mut workspace = workspace(&[]);
    let before = workspace.tabs_shape();
    workspace.new_tab(Win::Main, NewPane::Chat);
    let tab = workspace.close_tab(0, 0, 0).unwrap();
    let closed = ClosedTab {
        from: ClosedFrom::Checkout(Seat::here("/src/app").stand_in_id()),
        at: 0,
        tab,
    };
    cx.update(|cx| workspace.remember_closed(closed, cx));
    assert_ne!(workspace.tabs_shape(), before);
}

#[test]
fn a_checkout_with_tabs_moving_to_another_host_changes_the_tabs() {
    let mut workspace = workspace(&[]);
    workspace.push_tab(Win::Main, Tab::Single(crate::test_support::terminal_pane("term_1")));
    let before = workspace.tabs_shape();
    let to = koyo_gateway_control::DeviceId::from_bytes([2; 32]);
    let unit = workspace.unit_mut(0, 0).unwrap();
    unit.moving = Some(koyo_workspace_control::Moving {
        to,
        state: koyo_workspace_control::MoveState::Moving { environment: false },
    });
    let moving = workspace.tabs_shape();
    assert_ne!(moving, before, "its terminals' tabs stay as their terminals end");
    let unit = workspace.unit_mut(0, 0).unwrap();
    unit.host = crate::place::HostId::Member(to);
    unit.moving = None;
    assert_ne!(workspace.tabs_shape(), moving, "what its panes show is made on its host");
}
