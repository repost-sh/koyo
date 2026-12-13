use super::{PerWindow, Win};
use crate::model::Spot;
use crate::model::tests::{chat, loose, named, workspace};
use crate::place::HostId;

/// The titles of the tabs `by` lists on the main checkout, and of the one it shows.
fn listed(workspace: &crate::model::Workspace, by: Win) -> (Vec<String>, Option<String>) {
    let unit = &workspace.projects[0].branches[0];
    let titles = (unit.tabs().iter().enumerate())
        .filter(|(at, _)| workspace.lists(by, Spot::Checkout(0, 0, *at)))
        .map(|(_, tab)| tab.first().title.to_string())
        .collect();
    let shown = (workspace.tab_shown(by)).map(|tab| tab.first().title.to_string());
    (titles, shown)
}

#[test]
fn a_tab_torn_off_is_listed_by_both_windows_and_shown_by_each_as_it_chooses() {
    let mut workspace = workspace(&[]);
    for title in ["a", "b", "c"] {
        workspace.push_tab(Win::Main, chat(title));
    }
    let number = workspace
        .tear_tab(Win::Main, (0, 0, 1))
        .expect("a window of its own");
    let torn = Win::Torn(number);
    assert_eq!(workspace.holder_of(Spot::Checkout(0, 0, 1)), torn);
    assert_eq!(
        listed(&workspace, torn),
        (vec!["b".into()], Some("b".into()))
    );
    assert_eq!(
        listed(&workspace, Win::Main).1.as_deref(),
        Some("c"),
        "as it was"
    );
    workspace.push_tab(torn, chat("d"));
    assert_eq!(
        listed(&workspace, torn),
        (vec!["b".into(), "d".into()], Some("d".into()))
    );
    assert_eq!(
        listed(&workspace, Win::Main).0,
        ["a", "b", "c", "d"],
        "it lists them all"
    );
    assert_eq!(listed(&workspace, Win::Main).1.as_deref(), Some("c"));
    let unit = workspace.branch_mut(Win::Main).expect("the main checkout");
    unit.move_tab(Win::Main, 0, 3);
    assert_eq!(
        listed(&workspace, torn).1.as_deref(),
        Some("d"),
        "moves by the main window"
    );
    assert_eq!(listed(&workspace, Win::Main).1.as_deref(), Some("a"));
}

#[test]
fn a_window_closed_gives_back_what_it_held_where_it_was() {
    let mut workspace = workspace(&[]);
    for title in ["a", "b"] {
        workspace.push_tab(Win::Main, chat(title));
    }
    let number = workspace
        .tear_tab(Win::Main, (0, 0, 0))
        .expect("a window of its own");
    workspace.push_tab(Win::Torn(number), chat("c"));
    assert!(workspace.holds_any(number));
    workspace.forget_window(number);
    assert!(workspace.torn_windows().is_empty());
    assert!(!workspace.holds_any(number));
    let unit = &workspace.projects[0].branches[0];
    assert!(unit.holders().iter().all(|held| *held == Win::Main));
    assert_eq!(listed(&workspace, Win::Main).0, ["a", "b", "c"]);
}

#[test]
fn a_tab_restored_shows_in_the_main_window_and_its_window_holds_nothing() {
    let mut workspace = workspace(&[]);
    for title in ["a", "b"] {
        workspace.push_tab(Win::Main, chat(title));
    }
    let number = workspace
        .tear_tab(Win::Main, (0, 0, 0))
        .expect("a window of its own");
    assert!(workspace.restore_tab_to(Win::Main, (0, 0, 0)));
    assert!(
        !workspace.restore_tab_to(Win::Main, (0, 0, 0)),
        "back already"
    );
    assert_eq!(listed(&workspace, Win::Main).1.as_deref(), Some("a"));
    assert!(!workspace.holds_any(number), "its window holds nothing");
}

#[test]
fn a_project_torn_off_takes_every_tab_on_it_and_a_window_holding_one_holds_nothing() {
    let mut workspace = workspace(&["feature"]);
    for title in ["a", "b"] {
        workspace.push_tab(Win::Main, chat(title));
    }
    let tab = workspace
        .tear_tab(Win::Main, (0, 0, 1))
        .expect("a window of its own");
    let project = workspace
        .tear_project(Win::Main, 0)
        .expect("a window of its own");
    assert_eq!(workspace.project_holder(0), Win::Torn(project));
    assert!(
        !workspace.holds_any(tab),
        "its only tab went with the project"
    );
    assert_eq!(listed(&workspace, Win::Torn(project)).0, ["a", "b"]);
    assert_eq!(workspace.active_project(Win::Torn(project)), Some(0));
    assert!(
        workspace.tear_tab(Win::Main, (0, 0, 0)).is_none(),
        "its tabs go with it"
    );
    assert!(workspace.restore_project_to(Win::Main, 0));
    assert_eq!(workspace.project_holder(0), Win::Main);
    assert!(
        !workspace.holds_any(tab) && !workspace.holds_any(project),
        "the windows hold nothing, for the app to close"
    );
}

#[test]
fn a_worktree_git_lists_later_in_a_project_torn_off_is_listed_there() {
    let mut workspace = workspace(&["feature"]);
    let by = Win::Torn(
        workspace
            .tear_project(Win::Main, 0)
            .expect("a window of its own"),
    );
    let mut listed: Vec<_> = (workspace.projects[0].branches.iter())
        .map(|unit| unit.worktree.clone())
        .collect();
    let mut later = listed[1].clone();
    later.path = "/work/later".into();
    listed.push(later);
    workspace.set_worktrees((0, HostId::This), named(HostId::This, listed), &[]);
    assert_eq!(workspace.branches_listed(by, 0), [0, 1, 2]);
    assert_eq!(workspace.unit_holder(0, 2), by, "held with its project");
}

#[test]
fn a_worktree_torn_off_takes_every_tab_on_it_and_is_listed_alone_there() {
    let mut workspace = workspace(&["feature"]);
    workspace.select_branch(Win::Main, 0, 1);
    for title in ["a", "b"] {
        workspace.push_tab(Win::Main, chat(title));
    }
    let tab = workspace
        .tear_tab(Win::Main, (0, 1, 0))
        .expect("a window of its own");
    let number = workspace
        .tear_worktree(Win::Main, (0, 1))
        .expect("a window of its own");
    let by = Win::Torn(number);
    let project = &workspace.projects[0];
    assert_eq!(workspace.unit_holder(0, 1), by);
    assert_eq!(project.branches[1].holders(), [by, by], "every tab on it");
    assert!(
        !workspace.holds_any(tab),
        "its only tab went with the worktree"
    );
    assert_eq!(
        workspace.branches_listed(by, 0),
        [1],
        "it lists the worktree alone"
    );
    assert_eq!(workspace.branches_listed(Win::Main, 0), [0, 1]);
    assert!(workspace.unit_holder(0, 1).elsewhere_from(Win::Main));
    assert_eq!(workspace.selected_checkout(by), Some((0, 1)));
    assert_eq!(
        workspace
            .tab_shown(by)
            .map(|tab| tab.first().title.to_string())
            .as_deref(),
        Some("b")
    );
    assert!(
        workspace.tear_tab(Win::Main, (0, 1, 0)).is_none(),
        "its tabs go with it"
    );
    assert!(
        workspace.tear_worktree(Win::Main, (0, 1)).is_none(),
        "torn off already"
    );
    workspace.select_branch(Win::Main, 0, 0);
    assert!(workspace.restore_worktree_to(Win::Main, (0, 1)));
    assert!(
        !workspace.restore_worktree_to(Win::Main, (0, 1)),
        "back already"
    );
    assert!(
        !workspace.holds_any(number),
        "its window holds nothing, for the app to close"
    );
    assert_eq!(workspace.unit_holder(0, 1), Win::Main);
    assert_eq!(
        workspace.selected_checkout(Win::Main),
        Some((0, 1)),
        "selected here"
    );
}

#[test]
fn a_project_torn_off_takes_its_worktree_torn_off_before() {
    let mut workspace = workspace(&["feature"]);
    let worktree = workspace
        .tear_worktree(Win::Main, (0, 1))
        .expect("a window of its own");
    assert!(
        workspace.holds_any(worktree),
        "a worktree with no tab is held all the same"
    );
    let project = workspace
        .tear_project(Win::Main, 0)
        .expect("a window of its own");
    assert!(!workspace.holds_any(worktree), "it went with the project");
    assert_eq!(workspace.branches_listed(Win::Torn(project), 0), [0, 1]);
    workspace.forget_window(project);
    assert!(
        (0..2).all(|branch| workspace.unit_holder(0, branch) == Win::Main),
        "the main window's again"
    );
}

#[test]
fn a_window_torn_off_never_goes_by_the_number_of_one_that_closed() {
    let mut workspace = workspace(&[]);
    workspace.push_tab(Win::Main, chat("a"));
    let first = workspace
        .tear_tab(Win::Main, (0, 0, 0))
        .expect("a window of its own");
    workspace.forget_window(first);
    let next = workspace
        .tear_tab(Win::Main, (0, 0, 0))
        .expect("a window of its own");
    assert!(next > first, "{next} after {first}");
}

#[test]
fn a_tab_torn_off_a_torn_window_goes_back_to_it_as_its_window_closes() {
    let mut workspace = workspace(&[]);
    for title in ["a", "b"] {
        workspace.push_tab(Win::Main, chat(title));
    }
    let first = Win::Torn(workspace.tear_tab(Win::Main, (0, 0, 0)).expect("a window"));
    workspace.push_tab(first, chat("c"));
    assert!(
        workspace.tear_tab(Win::Main, (0, 0, 2)).is_none(),
        "not the main window's"
    );
    let second = workspace
        .tear_tab(first, (0, 0, 2))
        .expect("a window of its own");
    assert_eq!(
        workspace.torn_window(second).map(|torn| torn.from),
        Some(first)
    );
    let spot = Spot::Checkout(0, 0, 2);
    assert!(
        workspace.shows(first, spot) && !workspace.lists(first, spot),
        "dimmed there"
    );
    assert!(workspace.comes_back_to(first, Win::Torn(second)));
    workspace.forget_window(second);
    assert_eq!(workspace.holder_of(spot), first, "back where it came from");

    let third = workspace
        .tear_tab(first, (0, 0, 2))
        .expect("a window of its own");
    workspace.forget_window(first.torn().expect("a window torn off"));
    assert_eq!(workspace.holder_of(Spot::Checkout(0, 0, 0)), Win::Main);
    assert_eq!(
        workspace.torn_window(third).map(|torn| torn.from),
        Some(Win::Main),
        "torn off the main window now"
    );
    assert!(workspace.restore_tab_to(Win::Main, (0, 0, 2)));
    assert_eq!(workspace.holder_of(spot), Win::Main);
}

#[test]
fn a_worktree_torn_off_a_project_window_is_held_by_its_own_and_comes_back_to_it() {
    let mut workspace = workspace(&["feature"]);
    let project = Win::Torn(workspace.tear_project(Win::Main, 0).expect("a window"));
    assert!(
        !workspace.may_tear(project, 0, &crate::model::Whole::Project),
        "its own"
    );
    let worktree = workspace
        .tear_worktree(project, (0, 1))
        .expect("a window of its own");
    assert_eq!(
        workspace.unit_holder(0, 1),
        Win::Torn(worktree),
        "its own window first"
    );
    assert_eq!(workspace.unit_holder(0, 0), project);
    assert_eq!(
        workspace.branches_listed(project, 0),
        [0, 1],
        "dimmed there"
    );
    assert!(
        !workspace.restore_worktree_to(Win::Main, (0, 1)),
        "the main window shows its project away"
    );
    assert!(workspace.restore_worktree_to(project, (0, 1)));
    assert_eq!(workspace.unit_holder(0, 1), project);
    assert!(!workspace.holds_any(worktree));
}

#[test]
fn a_torn_window_sees_the_main_windows_choice_until_it_makes_its_own() {
    let mut chosen = PerWindow::new(1);
    assert_eq!(chosen.get(Win::Torn(4)), 1);
    assert_eq!(chosen.chosen(Win::Torn(4)), None);
    chosen.set(Win::Torn(4), 3);
    assert_eq!((chosen.get(Win::Main), chosen.get(Win::Torn(4))), (1, 3));
    for value in chosen.each_mut() {
        *value += 1;
    }
    assert_eq!((chosen.get(Win::Main), chosen.get(Win::Torn(4))), (2, 4));
    chosen.forget(4);
    assert_eq!(chosen.chosen(Win::Torn(4)), None);
}

/// The keys of the loose pages `by` lists, and the place of the one it shows.
fn pages(workspace: &crate::model::Workspace, by: Win) -> (Vec<u64>, Option<usize>) {
    let keys = workspace.loose(by).iter().map(|page| page.key()).collect();
    (keys, workspace.loose_shown(by))
}

#[test]
fn a_loose_page_torn_off_is_held_by_a_window_listing_no_project_and_comes_back() {
    let mut workspace = workspace(&[]);
    let (a, b) = (loose("a"), loose("b"));
    let (a_key, b_key) = (a.key(), b.key());
    workspace.add_loose(Win::Main, a, usize::MAX, true);
    workspace.add_loose(Win::Main, b, usize::MAX, false);
    assert!(
        !workspace.may_tear_loose(Win::Torn(9), a_key),
        "no window holds it but the main one"
    );

    let first = Win::Torn(
        workspace
            .tear_loose(Win::Main, a_key)
            .expect("a window of its own"),
    );
    let torn = workspace.torn_window(1).expect("open");
    assert_eq!(
        (&torn.project, torn.from),
        (&None, Win::Main),
        "it lists no project"
    );
    assert_eq!(
        pages(&workspace, first),
        (vec![a_key], Some(0)),
        "it lists the page and shows it"
    );
    assert_eq!(
        pages(&workspace, Win::Main),
        (vec![a_key, b_key], Some(0)),
        "the main window lists it still and shows it, open elsewhere"
    );
    let spot = workspace.spot_of(a_key).expect("open");
    assert!(workspace.holds_alone(spot) && !workspace.lists(first, Spot::Pinned));
    assert!(
        !workspace.may_tear_loose(Win::Main, a_key),
        "the main window holds it no more"
    );

    let c = loose("c");
    let c_key = c.key();
    workspace.add_loose(first, c, usize::MAX, true);
    assert_eq!(
        pages(&workspace, first),
        (vec![a_key, c_key], Some(1)),
        "opened there, held there"
    );
    let second = Win::Torn(
        workspace
            .tear_loose(first, c_key)
            .expect("torn off the first"),
    );
    assert_eq!(pages(&workspace, second), (vec![c_key], Some(0)));
    assert_eq!(
        pages(&workspace, first),
        (vec![a_key, c_key], Some(0)),
        "the first lists it dimmed, and shows the one it holds"
    );
    assert!(workspace.comes_back_to(first, second) && workspace.comes_back_to(Win::Main, second));

    assert!(workspace.restore_loose_to(Win::Main, c_key));
    assert!(!workspace.holds_any(2), "its window holds nothing");
    assert_eq!(
        pages(&workspace, Win::Main),
        (vec![a_key, c_key, b_key], Some(1)),
        "back where it was opened, after the first's, and shown"
    );
    workspace.forget_window(1);
    assert_eq!(
        workspace.loose_holder(a_key),
        Some(Win::Main),
        "given back as its window closed"
    );
    assert!(
        !workspace.restore_loose_to(Win::Main, a_key),
        "it's the main window's already"
    );
}
