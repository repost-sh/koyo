use crate::model::{Content, Edge, NewPane, Pane, PaneKind, Tab, TermRef, Win, Workspace};
use crate::place::Seat;
use crate::test_support::{grouped as zsh, term};

/// One project with its main checkout, which has one chat tab, shown.
fn workspace() -> Workspace {
    let mut workspace = crate::model::tests::workspace(&[]);
    workspace.new_tab(Win::Main, NewPane::Chat);
    workspace
}

fn here() -> Seat {
    Seat::here("/src/app")
}

/// This machine's terminal of handle `term_{at}`, called `zsh {at}`.
fn grouped(at: u8) -> crate::model::Grouped {
    zsh(&format!("term_{at}"), &format!("zsh {at}"))
}

fn t(at: u8) -> TermRef {
    term(&format!("term_{at}"))
}

/// The checkout's tabs, each as its panes' kinds.
fn kinds(workspace: &Workspace) -> Vec<Vec<PaneKind>> {
    let unit = workspace.branch(Win::Main).unwrap();
    (unit.tabs().iter())
        .map(|tab| tab.panes().iter().map(|pane| pane.kind()).collect())
        .collect()
}

/// The terminals of the checkout's group, and the one it shows.
fn group_of(workspace: &Workspace) -> (Vec<TermRef>, TermRef) {
    let unit = workspace.branch(Win::Main).unwrap();
    let group = unit.terminal_group().unwrap().1.terminal_group().unwrap();
    (group.held().cloned().collect(), group.shown().terminal.clone())
}

#[test]
fn every_terminal_opened_joins_its_checkouts_one_group() {
    let mut workspace = workspace();
    let first = workspace.add_terminal(&here(), grouped(1), false);
    let second = workspace.add_terminal(&here(), grouped(2), true);
    assert_eq!(first, second, "one pane holds both");
    assert_eq!(kinds(&workspace), [vec![PaneKind::Chat], vec![PaneKind::TerminalGroup]]);
    assert_eq!(group_of(&workspace), (vec![t(1), t(2)], t(2)), "the one selected is shown");
    assert_eq!(workspace.branch(Win::Main).unwrap().shown(Win::Main), Some(1));

    workspace.add_terminal(&here(), grouped(3), false);
    assert_eq!(
        group_of(&workspace),
        (vec![t(1), t(2), t(3)], t(2)),
        "one opened unseen waits its turn"
    );
    assert!(
        workspace
            .add_terminal(&Seat::here("/elsewhere"), grouped(4), true)
            .is_none()
    );
}

#[test]
fn a_terminal_taken_out_and_put_back_moves_between_its_tab_and_the_group() {
    let mut workspace = workspace();
    for at in [1, 2] {
        workspace.add_terminal(&here(), grouped(at), false);
    }
    let alone = workspace.detach_terminal(&t(1)).unwrap();
    assert_eq!(
        kinds(&workspace),
        [vec![PaneKind::Chat], vec![PaneKind::TerminalGroup], vec![PaneKind::Terminal]]
    );
    let unit = workspace.branch(Win::Main).unwrap();
    assert_eq!(unit.tab_with(alone), Some(2), "its tab comes right after the group's");
    assert_eq!(unit.pane(alone).unwrap().title.as_ref(), "zsh 1", "it keeps its title");
    assert_eq!(group_of(&workspace), (vec![t(2)], t(2)));

    let group = workspace.attach_terminal(alone).unwrap();
    assert_eq!(kinds(&workspace), [vec![PaneKind::Chat], vec![PaneKind::TerminalGroup]]);
    assert_eq!(group_of(&workspace), (vec![t(2), t(1)], t(1)), "back after the others, and shown");
    assert_eq!(workspace.branch(Win::Main).unwrap().tab_with(group), Some(1));
}

#[test]
fn the_groups_last_terminal_takes_its_pane_and_a_lone_terminal_makes_a_group() {
    let mut workspace = workspace();
    let group = workspace.add_terminal(&here(), grouped(1), false).unwrap();
    assert_eq!(workspace.detach_terminal(&t(1)), Some(group), "the pane is the terminal's now");
    assert_eq!(kinds(&workspace), [vec![PaneKind::Chat], vec![PaneKind::Terminal]]);
    assert_eq!(
        workspace
            .branch(Win::Main)
            .unwrap()
            .pane(group)
            .unwrap()
            .title
            .as_ref(),
        "zsh 1"
    );

    assert_eq!(workspace.attach_terminal(group), Some(group), "with no group, it becomes one");
    assert_eq!(group_of(&workspace), (vec![t(1)], t(1)));
    assert!(workspace.detach_terminal(&t(9)).is_none(), "no group holds it");
    let chat = workspace.branch(Win::Main).unwrap().tabs()[0].first().id;
    assert!(workspace.attach_terminal(chat).is_none(), "a chat isn't a terminal");
}

#[test]
fn a_terminal_let_go_leaves_its_group_and_the_last_closes_it() {
    let mut workspace = workspace();
    for at in [1, 2] {
        workspace.add_terminal(&here(), grouped(at), false);
    }
    assert!(workspace.retitle_terminal(&t(2), "vim".into()));
    assert!(!workspace.retitle_terminal(&t(2), "vim".into()), "the same title changes nothing");
    let listed: Vec<TermRef> = workspace
        .terminals_held()
        .map(|(_, held)| held.clone())
        .collect();
    assert_eq!(listed, [t(1), t(2)]);

    workspace.let_go_terminal(&t(1));
    assert_eq!(group_of(&workspace), (vec![t(2)], t(2)));
    workspace.let_go_terminal(&t(2));
    assert_eq!(kinds(&workspace), [vec![PaneKind::Chat]]);
    assert_eq!(workspace.terminals_held().count(), 0);
}

#[test]
fn a_terminal_that_ended_for_good_gives_its_place_to_the_one_opened_for_it() {
    let mut workspace = workspace();
    for at in [1, 2] {
        workspace.add_terminal(&here(), grouped(at), false);
    }
    assert!(workspace.renew_terminal(&t(1), t(3), "bash".into()));
    assert_eq!(group_of(&workspace), (vec![t(3), t(2)], t(3)), "in its place, shown as it was");
    let alone = workspace.detach_terminal(&t(2)).unwrap();
    assert!(workspace.renew_terminal(&t(2), t(4), "fish".into()));
    let unit = workspace.branch(Win::Main).unwrap();
    assert_eq!(unit.pane(alone).unwrap().drawn_terminal(), Some(&t(4)));
    assert_eq!(unit.pane(alone).unwrap().title.as_ref(), "fish");
    assert!(!workspace.renew_terminal(&t(9), t(5), "zsh".into()), "no pane showed it");
}

#[test]
fn a_terminal_picked_in_a_launcher_beside_a_pane_takes_its_place() {
    let mut workspace = workspace();
    workspace.add_terminal(&here(), grouped(1), false);
    let unit = workspace.branch_mut(Win::Main).unwrap();
    let chat = unit.tabs()[0].first().id;
    let launcher = Tab::Single(Pane::of(Content::Launcher));
    let launcher_id = launcher.first().id;
    unit.push(launcher, Win::Main);
    assert!(unit.drop_tab(Win::Main, 2, chat, Edge::Right), "a launcher beside the chat");
    assert!(workspace.enter_pane(launcher_id));

    assert!(
        workspace
            .branch(Win::Main)
            .unwrap()
            .in_split_launcher(Win::Main)
    );
    let alone = workspace
        .add_terminal_alone(&here(), grouped(2), true)
        .unwrap();
    let unit = workspace.branch(Win::Main).unwrap();
    assert_eq!(unit.tab_with(alone), Some(0), "beside the chat, where the launcher was");
    assert_eq!(unit.pane(alone).unwrap().drawn_terminal(), Some(&t(2)));
    assert_eq!(group_of(&workspace), (vec![t(1)], t(1)), "the group stays as it was");
}

#[test]
fn a_group_closed_out_of_a_split_comes_back_into_the_one_opened_since() {
    let mut workspace = workspace();
    let first = workspace.add_terminal(&here(), grouped(1), false).unwrap();
    let unit = workspace.branch_mut(Win::Main).unwrap();
    let chat = unit.tabs()[0].first().id;
    assert!(unit.drop_tab(Win::Main, 1, chat, Edge::Right), "the group beside the chat");
    let (pane, taken) = unit.tabs_mut()[0].take_kept(first).unwrap();
    workspace.add_terminal(&here(), grouped(2), false);

    let shown = workspace.restore_pane((0, 0, 0), pane, &taken);
    assert_eq!(kinds(&workspace), [vec![PaneKind::Chat], vec![PaneKind::TerminalGroup]]);
    assert_eq!(shown, 1, "the group's tab is shown");
    assert_eq!(group_of(&workspace).0, [t(2), t(1)], "its terminals joined the one opened since");
}

#[test]
fn a_group_arriving_on_a_checkout_with_one_joins_it() {
    let mut workspace = workspace();
    workspace.add_terminal(&here(), grouped(1), false);
    let closed = {
        let unit = workspace.branch_mut(Win::Main).unwrap();
        let chat = unit.tabs()[0].first().id;
        assert!(unit.drop_tab(Win::Main, 1, chat, Edge::Right), "the group splits the chat");
        unit.close(0).unwrap()
    };
    workspace.add_terminal(&here(), grouped(2), false);
    let unit = workspace.branch_mut(Win::Main).unwrap();
    let at = unit.insert(0, closed, Win::Main);
    assert_eq!(kinds(&workspace), [vec![PaneKind::Chat], vec![PaneKind::TerminalGroup]]);
    assert_eq!(at, 0, "the chat comes back alone");
    assert_eq!(group_of(&workspace).0, [t(2), t(1)], "its terminal joined the group");
}

#[test]
fn a_terminal_of_its_own_split_beside_a_chat_is_listed_retitled_and_let_go_alone() {
    let mut workspace = workspace();
    workspace.add_terminal(&here(), grouped(7), false);
    let alone = workspace.detach_terminal(&t(7)).unwrap();
    let unit = workspace.branch_mut(Win::Main).unwrap();
    let chat = unit.tabs()[0].panes()[0].id;
    assert!(unit.drop_tab(Win::Main, 1, chat, Edge::Right));
    assert_eq!(unit.tabs().len(), 1);
    assert_eq!(unit.pane(alone).unwrap().drawn_terminal(), Some(&t(7)));

    assert!(workspace.retitle_terminal(&t(7), "vim".into()));
    workspace.let_go_terminal(&t(7));
    let unit = workspace.branch(Win::Main).unwrap();
    assert!(matches!(
        unit.tabs(),
        [Tab::Single(Pane {
            content: Content::Chat(_),
            ..
        })]
    ));
}
