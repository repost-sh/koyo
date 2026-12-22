use super::*;
use koyo_agent::ids::ThreadId;
use koyo_gateway_control::DeviceId;
use koyo_git::Head;
use crate::browser::profiles::By;
use crate::place::HostId;

mod closed;

fn worktree(path: &str, branch: &str) -> Worktree {
    Worktree {
        path: path.into(),
        head: Head::Branch(branch.into()),
        is_main: path == "/src/app",
    }
}

/// `worktrees` as `host` lists them, each by the id a stand-in gives it, none ever moved.
pub(crate) fn named(host: HostId, worktrees: Vec<Worktree>) -> Vec<Listed> {
    (worktrees.into_iter())
        .map(|worktree| {
            let seat = Seat {
                host,
                path: worktree.path.clone(),
            };
            Listed::unmoved(seat.stand_in_id(), worktree)
        })
        .collect()
}

/// The ids a stand-in gives the worktrees at `paths` on this machine.
fn ids(paths: &[&str]) -> Vec<WorktreeId> {
    paths.iter().map(|path| Seat::here(*path).stand_in_id()).collect()
}

/// One project, `/src/app`, with its main checkout and the worktrees named.
pub(super) fn workspace(worktrees: &[&str]) -> Workspace {
    let mut workspace = Workspace::of_stand_ins([Seat::here("/src/app")]);
    let listed = std::iter::once(worktree("/src/app", "main"))
        .chain(
            worktrees
                .iter()
                .map(|name| worktree(&format!("/work/{name}"), name)),
        )
        .collect();
    workspace.set_worktrees((0, HostId::This), named(HostId::This, listed), &[]);
    workspace
}

/// A chat's tab, titled `title`.
pub(crate) fn chat(title: &str) -> Tab {
    let mut pane = Pane::new(NewPane::Chat).unwrap();
    pane.title = title.to_owned().into();
    Tab::Single(pane)
}

/// A loose page at `address`, of no project.
pub(crate) fn loose(address: &str) -> Loose {
    Loose {
        tab: page(address),
        project: None,
    }
}

/// A tab of a page at `address`, titled with it, its page not made yet.
pub(crate) fn page(address: &str) -> Tab {
    let unloaded = Unloaded {
        address: address.into(),
        favicon: None,
        restored: true,
        session: koyo_browser_ipc::Session::default(),
    };
    let content = Content::Browser(Browser::waiting(unloaded, By::Person));
    Tab::Single(Pane {
        title: address.to_owned().into(),
        ..Pane::of(content)
    })
}

/// One project with its main checkout and a worktree, the main one's tabs a chat and the pages
/// at `addresses`, the last shown.
pub(super) fn with_pages(addresses: &[&str]) -> Workspace {
    let mut workspace = workspace(&["feature"]);
    workspace.new_tab(Win::Main, NewPane::Chat);
    for address in addresses {
        workspace.push_tab(Win::Main, page(address));
    }
    workspace
}

/// The title of the tab shown.
pub(super) fn shown(workspace: &Workspace) -> String {
    let tab = workspace.tab_shown(Win::Main).expect("a tab");
    tab.first().title.to_string()
}

#[test]
fn a_tab_moves_to_another_checkout_and_shows_there() {
    let mut workspace = workspace(&["feat"]);
    for title in ["one", "two"] {
        workspace.unit_mut(0, 0).unwrap().push(
            Tab::Single(Pane {
                title: title.into(),
                ..Pane::new(NewPane::Chat).unwrap()
            }),
            Win::Main,
        );
    }
    workspace.unit_mut(0, 1).unwrap().push(
        Tab::Single(Pane {
            title: "three".into(),
            ..Pane::new(NewPane::Chat).unwrap()
        }),
        Win::Main,
    );
    let titles = |workspace: &Workspace, branch: usize| -> Vec<String> {
        (workspace.projects[0].branches[branch].tabs().iter())
            .map(|tab| tab.first().title.to_string())
            .collect()
    };
    assert!(workspace.move_tab_to_checkout(Win::Main, (0, 0, 1), (0, 1), 0));
    assert_eq!(titles(&workspace, 0), ["one"]);
    assert_eq!(titles(&workspace, 1), ["two", "three"]);
    assert_eq!(
        workspace.shown_tab(Win::Main),
        Some((0, 1, 0)),
        "it shows where it went"
    );
    assert!(workspace.move_tab_to_checkout(Win::Main, (0, 0, 0), (0, 1), 9));
    assert_eq!(titles(&workspace, 1), ["two", "three", "one"]);
    assert!(!workspace.move_tab_to_checkout(Win::Main, (0, 1, 0), (0, 1), 2));
    assert!(!workspace.move_tab_to_checkout(Win::Main, (0, 1, 0), (0, 5), 0));
    let unit = workspace.unit_mut(0, 1).unwrap();
    unit.push(Tab::Single(Pane::of(Content::Editor(None))), Win::Main);
    assert!(
        !workspace.move_tab_to_checkout(Win::Main, (0, 1, 3), (0, 0), 0),
        "the Editor stays with its checkout"
    );
    let feature = workspace.unit(0, 1).unwrap().seat();
    workspace.add_terminal(&feature, crate::test_support::grouped("term_1", "zsh"), false);
    assert!(
        !workspace.move_tab_to_checkout(Win::Main, (0, 1, 4), (0, 0), 0),
        "and so does its terminal group"
    );
}

#[test]
fn projects_are_called_by_their_folder() {
    let workspace = Workspace::of_stand_ins(["/src/app", "/src/site"].map(Seat::here));
    assert_eq!(workspace.projects[0].name, "app");
    assert_eq!(workspace.projects[1].name, "site");
}

#[test]
fn rereading_worktrees_keeps_tabs_and_selection() {
    let mut workspace = workspace(&["feat", "fix"]);
    workspace.select_branch(Win::Main, 0, 2);
    workspace.push_tab(Win::Main, Tab::Single(crate::test_support::terminal_pane("term_1")));
    let listed = vec![
        worktree("/src/app", "main"),
        worktree("/work/new", "new"),
        worktree("/work/fix", "fix"),
    ];
    workspace.set_worktrees((0, HostId::This), named(HostId::This, listed), &[]);
    let unit = workspace.branch(Win::Main).unwrap();
    assert_eq!(unit.name(), "fix");
    assert_eq!(unit.tabs().len(), 1);
    assert_eq!(workspace.project(Win::Main).unwrap().branches.len(), 3);
}

#[test]
fn a_selected_worktree_that_went_away_falls_back_to_the_main_checkout() {
    let mut first = workspace(&["feat"]);
    first.select_branch(Win::Main, 0, 1);
    let main = named(HostId::This, vec![worktree("/src/app", "main")]);
    first.set_worktrees((0, HostId::This), main, &[]);
    assert!(first.branch(Win::Main).unwrap().is_main());
    let mut moved = workspace(&["feat", "fix"]);
    moved.select_branch(Win::Main, 0, 2);
    let listed = vec![worktree("/work/feat", "feat"), worktree("/src/app", "main")];
    moved.set_worktrees((0, HostId::This), named(HostId::This, listed), &[]);
    assert!(moved.branch(Win::Main).unwrap().is_main());
}

/// The names of the project's worktrees, in the order they're listed.
fn listed(workspace: &Workspace) -> Vec<String> {
    let units = &workspace.projects[0].branches;
    units.iter().map(|unit| unit.name().to_string()).collect()
}

#[test]
fn a_worktree_moves_among_its_projects_and_the_selected_one_stays_selected() {
    let mut workspace = workspace(&["feat", "fix"]);
    workspace.select_branch(Win::Main, 0, 1);
    assert!(workspace.move_worktree(0, 0, 2), "main after the others");
    assert_eq!(listed(&workspace), ["feat", "fix", "main"]);
    assert_eq!(workspace.branch(Win::Main).unwrap().name(), "feat");
    assert!(workspace.move_worktree(0, 1, 0));
    assert_eq!(listed(&workspace), ["fix", "feat", "main"]);
    assert_eq!(workspace.branch(Win::Main).unwrap().name(), "feat");
    assert!(!workspace.move_worktree(0, 1, 1), "the same place");
    assert!(!workspace.move_worktree(0, 0, 3), "no such place");
    assert!(!workspace.move_worktree(1, 0, 1), "no such project");
    assert_eq!(listed(&workspace), ["fix", "feat", "main"]);
}

#[test]
fn worktrees_are_listed_in_the_order_kept_those_it_doesnt_name_after_it() {
    let mut workspace = workspace(&["feat", "fix", "new"]);
    workspace.select_branch(Win::Main, 0, 2);
    let git: Vec<Listed> = (workspace.projects[0].branches.iter())
        .map(|unit| Listed::unmoved(unit.id.clone(), unit.worktree.clone()))
        .collect();
    let order = ids(&["/work/fix", "/gone", "/src/app"]);
    workspace.set_worktrees((0, HostId::This), git.clone(), &order);
    assert_eq!(listed(&workspace), ["fix", "main", "feat", "new"]);
    assert_eq!(
        workspace.branch(Win::Main).unwrap().name(),
        "fix",
        "still selected"
    );
    assert_eq!(
        workspace.projects[0].worktree_ids()[..2],
        ids(&["/work/fix", "/src/app"])
    );
    workspace.set_worktrees((0, HostId::This), git, &[]);
    assert_eq!(
        listed(&workspace),
        ["main", "feat", "fix", "new"],
        "none kept: git's order"
    );
}

#[test]
fn a_detached_checkout_is_named_after_its_commit() {
    let unit = BranchUnit::new(Seat::here("/work/x").stand_in_id(), HostId::This, Worktree {
        head: Head::Detached("0123456789abcdef".into()),
        ..worktree("/work/x", "x")
    });
    assert_eq!(unit.name(), "detached at 0123456");
}

#[test]
fn a_project_held_again_is_the_one_listed_and_another_key_is_another_project() {
    let mut workspace = Workspace::of_stand_ins(["/a", "/b"].map(Seat::here));
    let key = Seat::here("/a").stand_in_key();
    assert_eq!(workspace.hold_project(&key, "a".into(), Seat::here("/a")), 0);
    assert_eq!(workspace.add_stand_in(Seat::here("/c")), 2);
    assert_eq!(workspace.active_project(Win::Main), Some(2));
    assert_eq!(workspace.projects.len(), 3);
}

#[test]
fn one_project_on_two_hosts_has_each_hosts_checkout_each_with_its_own_tabs() {
    let member = HostId::Member(DeviceId::from_bytes([1; 32]));
    let here = Seat::here("/src/app");
    let there = Seat {
        host: member,
        path: "/src/app".into(),
    };
    let key = Key::Remote {
        remote: "github.com/owner/app".into(),
    };
    let mut workspace = Workspace::default();
    assert_eq!(workspace.hold_project(&key, "app".into(), there.clone()), 0);
    assert_eq!(workspace.hold_project(&key, "app".into(), here.clone()), 0, "one project");
    for host in [member, HostId::This] {
        let main = named(host, vec![worktree("/src/app", "main")]);
        workspace.set_worktrees((0, host), main, &[]);
    }
    let parts: Vec<HostId> = workspace.projects[0].parts().map(|part| part.seat.host).collect();
    assert_eq!(parts, [HostId::This, member], "this machine's first");
    workspace.add_terminal(&here, crate::test_support::grouped("term_1", "zsh"), false);
    workspace.add_chat_tab(&there, ThreadId("t".into()), "claude", false);
    assert_eq!(workspace.unit_at(&here), Some((0, 0)));
    assert_eq!(workspace.unit_at(&there), Some((0, 1)));
    let kinds = |branch: usize| -> Vec<PaneKind> {
        let tabs = workspace.projects[0].branches[branch].tabs().iter();
        tabs.map(|tab| tab.first().kind()).collect()
    };
    assert_eq!((kinds(0), kinds(1)), (vec![PaneKind::TerminalGroup], vec![PaneKind::Chat]));
    let unit = &workspace.projects[0].branches[1];
    assert_eq!((unit.seat(), unit.local()), (there, None), "not this machine's");
    workspace.let_go(0, &HostId::This, &[]);
    let left: Vec<HostId> = workspace.projects[0].branches.iter().map(|unit| unit.host).collect();
    assert_eq!(left, [member], "the other host's stays");
    workspace.let_go(0, &member, &[]);
    assert!(workspace.projects.is_empty(), "held by no host, it goes");
}

/// A worktree one host lists that the window has on another is where that host has it now, with
/// its tabs, still selected; a host's listing takes away only what that host has.
#[test]
fn a_worktree_another_host_lists_keeps_its_tabs_there() {
    let member = HostId::Member(DeviceId::from_bytes([1; 32]));
    let mut workspace = workspace(&["feat"]);
    let key = workspace.projects[0].key.clone();
    let there = Seat {
        host: member,
        path: "/srv/app".into(),
    };
    workspace.hold_project(&key, "app".into(), there);
    workspace.select_branch(Win::Main, 0, 1);
    workspace.push_tab(Win::Main, Tab::Single(crate::test_support::terminal_pane("term_1")));
    let feat = workspace.projects[0].branches[1].id.clone();
    let moved = Worktree {
        path: "/srv/work/feat".into(),
        ..worktree("/work/feat", "feat")
    };
    workspace.set_worktrees((0, member), vec![Listed::unmoved(feat.clone(), moved)], &[]);
    assert_eq!(workspace.projects[0].branches.len(), 2, "one worktree, where it is now");
    let unit = workspace.branch(Win::Main).unwrap();
    assert_eq!(unit.id, feat, "still selected");
    let at = Seat {
        host: member,
        path: "/srv/work/feat".into(),
    };
    assert_eq!((unit.seat(), unit.tabs().len()), (at, 1), "with its tab");
    let main = named(HostId::This, vec![worktree("/src/app", "main")]);
    workspace.set_worktrees((0, HostId::This), main, &[]);
    assert!(workspace.unit_of(&feat).is_some(), "this machine's listing takes only its own");
}

#[test]
fn showing_no_project_answers_none_everywhere_until_one_is_selected() {
    let mut workspace = Workspace::of_stand_ins(["/a", "/b"].map(Seat::here));
    workspace.select_project(None);
    assert!(workspace.project(Win::Main).is_none());
    assert!(workspace.branch(Win::Main).is_none() && workspace.shown_tab(Win::Main).is_none());
    workspace.select_project(Some(5));
    assert!(
        workspace.project(Win::Main).is_none(),
        "past the list is none too"
    );
    workspace.select_project(Some(1));
    assert_eq!(workspace.active_project(Win::Main), Some(1));
}

#[test]
fn removing_the_selected_last_project_selects_the_one_before() {
    let mut workspace = Workspace::of_stand_ins(["/a", "/b"].map(Seat::here));
    workspace.select_project(Some(1));
    workspace.remove_project(1);
    assert_eq!(workspace.active_project(Win::Main), Some(0));
    workspace.remove_project(0);
    assert!(workspace.project(Win::Main).is_none());
}

#[test]
fn a_workspace_without_projects_has_nothing_selected() {
    let mut workspace = Workspace::default();
    workspace.new_tab(Win::Main, NewPane::Chat);
    assert!(workspace.branch(Win::Main).is_none());
}

#[test]
fn a_pane_is_the_persons_unless_it_is_a_page_an_agent_opened() {
    for pane in NewPane::ALL.into_iter().filter_map(Pane::new) {
        assert_eq!(pane.by(), By::Person, "{:?}", pane.kind());
    }
    let waiting = [
        Pane::of_unopened_viewer("/src/app/shot.png".into()),
        Pane::of(Content::Editor(None)),
    ];
    for pane in waiting {
        assert_eq!(pane.by(), By::Person);
    }
    let unloaded = Unloaded {
        address: "https://agent.example/".into(),
        favicon: None,
        restored: true,
        session: koyo_browser_ipc::Session::default(),
    };
    let agents = Pane::of(Content::Browser(Browser::waiting(unloaded, By::Agent)));
    assert_eq!(agents.by(), By::Agent);
}

#[test]
fn a_pane_waiting_to_open_is_titled_as_what_it_opens() {
    let picture = Pane::of_unopened_viewer("/src/app/shot.png".into());
    assert_eq!(
        (picture.kind(), picture.title.as_ref()),
        (PaneKind::Viewer, "shot.png")
    );
    let editor = Pane::of(Content::Editor(None));
    assert_eq!((editor.kind(), editor.title.as_ref()), (PaneKind::Editor, "Editor"));
}
