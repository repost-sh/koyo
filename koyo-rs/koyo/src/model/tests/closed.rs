//! Closed tabs: what closing one leaves active, and bringing one back where it was.

use super::*;

/// The tab `back` brings back, and where it goes.
fn tab_back(back: Option<Back>) -> (ClosedTab, Spot) {
    match back {
        Some(Back::Tab(closed, spot)) => (closed, spot),
        other => panic!("a tab to bring back, not {other:?}"),
    }
}

fn unit_with_tabs(count: usize, active: usize) -> Workspace {
    let mut workspace = workspace(&[]);
    let unit = workspace.branch_mut(Win::Main).unwrap();
    for _ in 0..count {
        unit.push(
            Tab::Single(Pane {
                title: "chat".into(),
                ..Pane::new(NewPane::Chat).unwrap()
            }),
            Win::Main,
        );
    }
    unit.show(Win::Main, active);
    workspace
}

#[test]
fn closing_a_tab_before_the_active_one_keeps_the_same_tab_active() {
    let mut workspace = unit_with_tabs(3, 2);
    workspace.close_tab(0, 0, 0);
    assert_eq!(
        workspace.branch(Win::Main).unwrap().shown(Win::Main),
        Some(1)
    );
}

#[test]
fn closing_the_last_active_tab_activates_its_left_neighbour() {
    let mut workspace = unit_with_tabs(3, 2);
    workspace.close_tab(0, 0, 2);
    assert_eq!(
        workspace.branch(Win::Main).unwrap().shown(Win::Main),
        Some(1)
    );
}

#[gpui_kit::test]
fn a_closed_tab_comes_back_where_it_was_and_shows(cx: &mut gpui_kit::TestAppContext) {
    let mut workspace = unit_with_tabs(3, 0);
    let ids = |workspace: &Workspace| {
        let tabs = workspace.branch(Win::Main).unwrap().tabs();
        tabs.iter().map(|tab| tab.panes()[0].id).collect::<Vec<_>>()
    };
    let before = ids(&workspace);
    let tab = workspace.close_tab(0, 0, 1).unwrap();
    let closed = ClosedTab {
        from: ClosedFrom::Checkout(Seat::here("/src/app").stand_in_id()),
        at: 1,
        tab,
    };
    cx.update(|cx| workspace.remember_closed(closed, cx));
    let (closed, at) = tab_back(workspace.take_closed(|_| true));
    assert_eq!(at, Spot::Checkout(0, 0, 1));
    workspace.restore_tab((0, 0, 1), closed.tab);
    assert_eq!(ids(&workspace), before);
    assert_eq!(
        workspace.branch(Win::Main).unwrap().shown(Win::Main),
        Some(1)
    );
    assert!(
        workspace.take_closed(|_| true).is_none(),
        "each closed tab comes back once"
    );
}

/// A checkout has one Editor at most: a tab closed with its Editor, brought back once the
/// checkout has another, comes back without it, and a tab that held only the Editor shows the
/// checkout's in its place.
#[test]
fn a_tab_brought_back_leaves_its_editor_to_the_one_the_checkout_has() {
    let mut workspace = unit_with_tabs(1, 0);
    let editor = || Pane::of(Content::Editor(None));
    let chat = Pane::new(NewPane::Chat).unwrap();
    let chat_id = chat.id;
    let split = Tab::beside(Tab::Single(chat), Tab::Single(editor()));
    let alone = Tab::Single(editor());
    let unit = workspace.branch_mut(Win::Main).unwrap();
    unit.push(Tab::Single(editor()), Win::Main);
    let editors = |workspace: &Workspace| {
        let tabs = workspace.branch(Win::Main).unwrap().tabs();
        (tabs.iter().flat_map(Tab::panes))
            .filter(|pane| pane.kind() == PaneKind::Editor)
            .count()
    };
    let back = workspace.restore_tab((0, 0, 0), split);
    assert_eq!(editors(&workspace), 1);
    let tab = &workspace.branch(Win::Main).unwrap().tabs()[back];
    assert_eq!(
        tab.panes().iter().map(|pane| pane.id).collect::<Vec<_>>(),
        [chat_id]
    );
    let back = workspace.restore_tab((0, 0, 0), alone);
    assert_eq!(editors(&workspace), 1);
    let unit = workspace.branch(Win::Main).unwrap();
    assert_eq!(unit.tabs()[back].first().kind(), PaneKind::Editor);
    assert_eq!(unit.shown(Win::Main), Some(back));
}

#[gpui_kit::test]
fn closed_tabs_of_a_checkout_gone_since_are_let_go(cx: &mut gpui_kit::TestAppContext) {
    let mut workspace = unit_with_tabs(2, 0);
    for (checkout, at) in [("/src/app", 0), ("/work/gone", 0)] {
        let tab = workspace.close_tab(0, 0, 0).unwrap();
        let closed = ClosedTab {
            from: ClosedFrom::Checkout(Seat::here(checkout).stand_in_id()),
            at,
            tab,
        };
        cx.update(|cx| workspace.remember_closed(closed, cx));
    }
    let (_, at) = tab_back(workspace.take_closed(|_| true));
    assert_eq!(at, Spot::Checkout(0, 0, 0));
    assert!(workspace.take_closed(|_| true).is_none());
}

#[gpui_kit::test]
fn a_closed_loose_page_goes_back_to_its_space_and_a_take_of_worktree_tabs_leaves_it(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut workspace = unit_with_tabs(1, 0);
    let tab = workspace.branch(Win::Main).unwrap().tabs()[0].clone();
    let loose = ClosedFrom::Loose {
        space: 7,
        project: Some(Seat::here("/src/app").stand_in_key()),
    };
    for from in [ClosedFrom::Checkout(Seat::here("/src/app").stand_in_id()), loose.clone()] {
        let closed = ClosedTab {
            from,
            at: 0,
            tab: tab.clone(),
        };
        cx.update(|cx| workspace.remember_closed(closed, cx));
    }
    let checkout = |from: &ClosedFrom| matches!(from, ClosedFrom::Checkout(_));
    let (_, back) = tab_back(workspace.take_closed(checkout));
    assert_eq!(back, Spot::Checkout(0, 0, 0));
    assert!(workspace.take_closed(checkout).is_none());
    let (closed, back) = tab_back(workspace.take_closed(|_| true));
    let key = tab.first().id;
    assert_eq!((closed.from, back), (loose, Spot::Loose(7, key)));
}

#[gpui_kit::test]
fn only_the_newest_closed_tabs_are_kept(cx: &mut gpui_kit::TestAppContext) {
    let mut workspace = unit_with_tabs(1, 0);
    let tab = workspace.branch(Win::Main).unwrap().tabs()[0].clone();
    for at in 0..KEPT + 5 {
        let closed = ClosedTab {
            from: ClosedFrom::Checkout(Seat::here("/src/app").stand_in_id()),
            at,
            tab: tab.clone(),
        };
        cx.update(|cx| workspace.remember_closed(closed, cx));
    }
    let mut kept = 0;
    while workspace.take_closed(|_| true).is_some() {
        kept += 1;
    }
    assert_eq!(kept, KEPT);
}
