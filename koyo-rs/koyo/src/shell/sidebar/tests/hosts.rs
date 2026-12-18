//! The sidebar's projects with other hosts in the pool (`docs/hosts.md` 6.1): every host's in one
//! list, under no heading, dragged among them all; a worktree on another host with its host's name
//! on its row; an offline host's projects kept in their space; New Project for this Mac alone; and
//! a project added on this Mac and removed from each host through that host's own workspace
//! service.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Context, Entity, MenuItem, Pixels, TestAppContext, px,
};
use koyo_agent::model::{Status, ThreadSummary};
use koyo_gateway_control::DeviceId;
use koyo_workspace_control::Listing;

use super::drag;
use super::super::branches::Checkout;
use crate::shell::elements::QUIET_GAP;
use crate::hosts::{self, Daemon, Heard, Host, Hosts, Member};
use crate::model::{Content, Pane, Tab, Win};
use crate::place::{HostId, Key, Seat};
use crate::projects::{AddProject, WorktreeRead};
use crate::settings::{self, SetTabs, Tabs};
use crate::shell::{Shared, Shell};
use crate::test_support::{act, draw, drawn, repo, scratch, shell_with};
use crate::workspace_service::stand_in::{main_checkout, serve_here, served_member, until};

/// What `task` ends with, run as what it waits on comes from threads of its own.
fn finished<T: 'static>(task: gpui_kit::Task<T>, what: &str, cx: &mut TestAppContext) -> T {
    let done = Rc::new(RefCell::new(None));
    let landing = Rc::clone(&done);
    cx.update(|cx| {
        cx.spawn(async move |_| *landing.borrow_mut() = Some(task.await))
            .detach();
    });
    until(cx, what, |_| done.borrow().is_some());
    done.borrow_mut().take().unwrap()
}

/// What `change` makes of what `shell`'s window draws, the app's shared state.
fn shared<T>(
    shell: &Entity<Shell>,
    cx: &mut TestAppContext,
    change: impl FnOnce(&mut Shared, &mut Context<Shared>) -> T,
) -> T {
    shell.update(cx, |shell, cx| shell.shared.update(cx, change))
}

fn key(byte: u8) -> DeviceId {
    DeviceId::from_bytes([byte; 32])
}

/// `host`'s project at `root`, added to the window as its host listed it, in the space shown.
fn listed_on(shell: &Entity<Shell>, host: HostId, root: &Path, cx: &mut TestAppContext) -> Key {
    let listed = Seat {
        host,
        path: root.to_owned(),
    };
    let project = listed.stand_in_project();
    let key = project.key.clone();
    shared(shell, cx, |shared, cx| shared.take_projects(host, vec![project], cx));
    key
}

/// The hosts of the projects the sidebar lists in the space shown, in its order.
fn hosts_listed(shell: &Entity<Shell>, cx: &TestAppContext) -> Vec<Vec<HostId>> {
    cx.read(|cx| {
        let (by, shared) = (shell.read(cx).win, shell.read(cx).shared.read(cx));
        (shared.space_projects(by, cx).into_iter())
            .map(|at| shared.workspace.projects[at].parts().map(|part| part.seat.host).collect())
            .collect()
    })
}

/// The sidebar lists every host's projects in one list, under no heading, dragged among them all:
/// the space keeps the order by their keys.
#[gpui_kit::test]
fn the_sidebar_lists_every_hosts_projects_in_one_list_under_no_heading(cx: &mut TestAppContext) {
    let (here, there) = (
        repo("sidebar-hosts-here", &[("README.md", "hi\n")]),
        repo("sidebar-hosts-there", &[("README.md", "hi\n")]),
    );
    let (window, shell) = shell_with(&[&here], cx);
    cx.update(|cx| hosts::set_members(cx, vec![Member::unreachable(key(2), "Studio")]));
    let member = HostId::Member(key(2));
    let theirs = listed_on(&shell, member, &there, cx);
    draw(window, cx);
    assert_eq!(hosts_listed(&shell, cx), [[HostId::This], [member]]);
    assert!(drawn(window, "sidebar-project-1", cx).is_some(), "the member's, in the same list");
    for heading in ["sidebar-host-This Mac", "sidebar-host-Studio"] {
        assert!(drawn(window, heading, cx).is_none(), "no {heading}");
    }

    drag(window, "sidebar-project-1", "sidebar-project-0", cx);
    assert_eq!(hosts_listed(&shell, cx), [[member], [HostId::This]], "the member's first");
    let ours = Seat::here(&here).stand_in_key();
    let kept = cx.read(|cx| settings::get(cx).shown_space().map(|space| space.projects.clone()));
    assert_eq!(kept, Some(vec![theirs, ours]), "kept by key");
}

/// A window listing one project whose main checkout is on this Mac and on member `name`, as
/// `(window, shell, the member, where the member holds it)`.
fn main_on_both(
    name: &str,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<Shell>, HostId, PathBuf) {
    let (here, there) = (
        repo("sidebar-row-here", &[("README.md", "hi\n")]),
        repo("sidebar-row-there", &[("README.md", "hi\n")]),
    );
    let (window, shell) = shell_with(&[&here], cx);
    cx.update(|cx| settings::update(cx, |settings| settings.tabs = Tabs::TopRail));
    cx.update(|cx| hosts::set_members(cx, vec![Member::unreachable(key(7), name)]));
    let member = HostId::Member(key(7));
    let theirs = koyo_workspace_control::Project {
        path: there.clone(),
        ..Seat::here(&here).stand_in_project()
    };
    let at = Seat {
        host: member,
        path: there.clone(),
    };
    let listing = Listing {
        worktrees: vec![main_checkout(&there)],
        user: None,
    };
    shared(&shell, cx, |shared, cx| {
        shared.take_projects(member, vec![theirs], cx);
        shared.show_worktrees_on(&at, WorktreeRead::of(WorktreeRead::number(), Ok(listing)), cx);
    });
    (window, shell, member, there)
}

/// A worktree on another host carries the host's name after its branch, and how its link stands
/// while it isn't online (`Hosts::on_row`); this Mac's says nothing of its host. A project with
/// main checkouts on two hosts lists both, this Mac's first.
#[gpui_kit::test]
fn a_worktree_on_another_host_has_its_hosts_name_on_its_row(cx: &mut TestAppContext) {
    let (window, shell, member, _) = main_on_both("Studio", cx);
    let mains = cx.read(|cx| {
        let units = &shell.read(cx).shared.read(cx).workspace.projects[0].branches;
        units.iter().map(|unit| (unit.host, unit.is_main())).collect::<Vec<_>>()
    });
    assert_eq!(mains, [(HostId::This, true), (member, true)], "this Mac's first");
    assert!(drawn(window, "sidebar-branch-host-0-0", cx).is_none(), "nothing of this Mac");
    assert!(drawn(window, "sidebar-branch-host-0-1", cx).is_some(), "the member's name");
}

/// A row short of room for all it says keeps, in this order, its branch's name, as wide as on
/// this Mac's row above; how its host's link stands, as wide before a chat's mark as without it;
/// and its host's name, which tells two main checkouts apart. "checkout" gives way first: cut to
/// its first letter, then gone with the gap before it, its room going to the host's name, so an
/// offline main checkout, with a chat's mark or without, keeps its host's name, in full or
/// cut once "checkout" is gone. This Mac's row says "checkout" in full. The host's name
/// grows a letter at a time through every room "checkout" can be left.
#[gpui_kit::test]
fn a_short_row_keeps_the_branch_the_link_and_the_hosts_name_before_checkout(
    cx: &mut TestAppContext,
) {
    let (window, shell, member, there) = main_on_both("Second Mac", cx);
    cx.update(|cx| hosts::heard(cx, &member, Daemon::Workspace, Heard::Failed));
    let bounds = |selector: &str, cx: &mut TestAppContext| {
        drawn(window, selector, cx).unwrap_or_else(|| panic!("{selector} is drawn"))
    };
    let measured = cx.update_window(window, |_, window, cx| {
        (Checkout::measured(window, cx), QUIET_GAP.to_pixels(window.rem_size()))
    });
    let (word, gap) = measured.expect("the window");
    let ours = bounds("sidebar-branch-checkout-0-0", cx);
    assert_eq!(ours.size.width, word.full - gap, "this Mac's \"checkout\", {ours:?}");
    let longest = "Second Mac Studio";
    for letters in 1..=longest.len() {
        let name = &longest[..letters];
        cx.update(|cx| hosts::set_members(cx, vec![Member::unreachable(key(7), name)]));
        gives_its_room_up(window, (word.least - gap, gap), cx);
    }
    cx.update(|cx| hosts::set_members(cx, vec![Member::unreachable(key(7), "Second Mac")]));
    let alone = (bounds("sidebar-branch-link-0-1", cx), bounds("sidebar-branch-host-0-1", cx));

    let chats = shell.read_with(cx, |shell, cx| shell.shared.read(cx).chat_tabs.of(&member).cloned());
    let summary = ThreadSummary {
        status: Status::Working,
        ..crate::chat::tests::summary("0001", &there, "A chat", true)
    };
    let chats = chats.expect("the member's chats");
    chats.update(cx, |chats, cx| chats.hear_summaries(vec![summary], cx));
    let mark = bounds("sidebar-branch-mark-0-1", cx);
    let (ours, theirs) = (bounds("sidebar-branch-title-0-0", cx), bounds("sidebar-branch-title-0-1", cx));
    let row = bounds("sidebar-branch-0-1", cx);
    assert_eq!(theirs.size.width, ours.size.width, "{theirs:?} on {row:?}");
    let link = bounds("sidebar-branch-link-0-1", cx);
    assert_eq!(link.size.width, alone.0.size.width, "{link:?} beside {mark:?} on {row:?}");
    assert!(link.right() <= mark.left(), "{link:?} before {mark:?}");
    let name = bounds("sidebar-branch-host-0-1", cx);
    assert!(name.size.width > px(0.), "the host's name, {name:?}, on {row:?}");
    assert!(name.right() <= link.left(), "{name:?} before {link:?}");
    let shown = gives_its_room_up(window, (word.least - gap, gap), cx);
    let full = name.size.width == alone.1.size.width;
    assert!(full || !shown, "{name:?} cut while \"checkout\" shows");
}

/// Whether the member's main checkout's row, the second of the first project's, shows its
/// "checkout": at least as wide as `ellipsis` on the row's line, or with its room given up, the
/// host's name then one `gap` after the branch's.
fn gives_its_room_up(
    window: AnyWindowHandle,
    (ellipsis, gap): (Pixels, Pixels),
    cx: &mut TestAppContext,
) -> bool {
    let row = drawn(window, "sidebar-branch-0-1", cx).expect("the member's row");
    let checkout = drawn(window, "sidebar-branch-checkout-0-1", cx);
    let shown = checkout.is_some_and(|word| word.size.width > px(0.) && word.top() < row.bottom());
    let (title, name) = (
        drawn(window, "sidebar-branch-title-0-1", cx).expect("the branch"),
        drawn(window, "sidebar-branch-host-0-1", cx).expect("the host's name"),
    );
    if shown {
        assert!(checkout.is_some_and(|word| word.size.width >= ellipsis), "{checkout:?} on {row:?}");
    } else {
        assert_eq!(name.left() - title.right(), gap, "{name:?} after {title:?}, {checkout:?} gone");
    }
    shown
}

/// A tab of a worktree on another host says after its title what the worktree's row says of the
/// host's link (`docs/hosts.md` 6.1): on the top rail and in its pane's header, and down the
/// sidebar with the tabs there, while the host can't be reached, and nothing once it's back. A
/// tab of this Mac's worktree says nothing of it.
#[gpui_kit::test]
fn a_worktrees_tabs_say_what_its_row_says_of_its_hosts_link(cx: &mut TestAppContext) {
    let (window, shell, member, _) = main_on_both("Studio", cx);
    cx.update(|cx| cx.set_reduce_motion(true));
    let [ours, theirs] = [0, 1].map(|branch| {
        shared(&shell, cx, |shared, _| {
            let pane = Pane::of(Content::Editor(None));
            let id = pane.id;
            let unit = shared.workspace.unit_mut(0, branch).expect("the checkout");
            unit.push(Tab::Single(pane), Win::Main);
            id
        })
    });
    let says = |place: &str, id: u64, cx: &mut TestAppContext| {
        drawn(window, format!("{place}-link-{id}"), cx).is_some()
    };
    let row_says = |cx: &mut TestAppContext| drawn(window, "sidebar-branch-link-0-1", cx).is_some();
    let show = |branch: usize, cx: &mut TestAppContext| {
        shared(&shell, cx, |shared, cx| {
            shared.workspace.select_branch(Win::Main, 0, branch);
            cx.notify();
        });
    };
    cx.update(|cx| hosts::heard(cx, &member, Daemon::Workspace, Heard::Failed));
    show(0, cx);
    assert!(!says("rail-tab", ours, cx), "nothing on this Mac's tab");
    assert!(!says("pane-header", ours, cx), "nor in its pane's header");
    show(1, cx);
    assert!(row_says(cx), "the member's row says it");
    assert!(says("rail-tab", theirs, cx), "and its tab on the rail");
    assert!(says("pane-header", theirs, cx), "and its pane's header");
    act(window, SetTabs(Tabs::Sidebar), cx);
    assert!(says("sidebar-tab", theirs, cx), "and its tab down the sidebar");
    assert!(!says("sidebar-tab", ours, cx), "nothing on this Mac's there");

    for daemon in [Daemon::Terminals, Daemon::Chats, Daemon::Workspace] {
        cx.update(|cx| hosts::heard(cx, &member, daemon, Heard::Up));
    }
    assert!(!row_says(cx), "back, its row says nothing");
    assert!(!says("sidebar-tab", theirs, cx), "nor its tab down the sidebar");
    assert!(!says("pane-header", theirs, cx), "nor its pane's header");
    act(window, SetTabs(Tabs::TopRail), cx);
    assert!(!says("rail-tab", theirs, cx), "nor its tab on the rail");
}

#[gpui_kit::test]
fn an_offline_hosts_projects_stay_in_their_space(cx: &mut TestAppContext) {
    let (here, there) = (
        repo("sidebar-offline-here", &[("README.md", "hi\n")]),
        repo("sidebar-offline-there", &[("README.md", "hi\n")]),
    );
    let (_, shell) = shell_with(&[&here], cx);
    cx.update(|cx| hosts::set_members(cx, vec![Member::unreachable(key(3), "Away")]));
    let member = HostId::Member(key(3));
    let theirs = listed_on(&shell, member, &there, cx);
    cx.run_until_parked();
    shared(&shell, cx, |shared, cx| {
        shared.take_projects(HostId::This, vec![Seat::here(&here).stand_in_project()], cx);
    });
    let kept = cx.read(|cx| {
        (settings::get(cx).spaces.iter()).any(|space| space.projects.contains(&theirs))
    });
    assert!(kept, "a host that didn't answer keeps its projects in their space");
    assert_eq!(hosts_listed(&shell, cx), [[HostId::This], [member]], "still listed");
}

/// A space with no project shows the one row that adds one, on this machine, whatever other host
/// the pool has.
#[gpui_kit::test]
fn a_space_with_no_project_shows_one_row_that_adds_one(cx: &mut TestAppContext) {
    let (window, shell) = shell_with(&[], cx);
    cx.update(|cx| hosts::set_members(cx, vec![Member::unreachable(key(5), "Away")]));
    cx.run_until_parked();
    draw(window, cx);
    assert!(hosts_listed(&shell, cx).is_empty());
    assert!(drawn(window, "sidebar-add-project", cx).is_some());
    assert!(drawn(window, "sidebar-add-project-Away", cx).is_none(), "none for the member");
}

/// The File menu's New Project entries, as the bar sets them: name, and whether greyed.
fn new_projects() -> Vec<(String, bool)> {
    let file = (crate::bar().into_iter()).find(|menu| menu.name.as_ref() == "File");
    (file.unwrap().items.into_iter())
        .filter_map(|item| match item {
            MenuItem::Action {
                name,
                action,
                disabled,
                ..
            } => {
                action.as_any().downcast_ref::<AddProject>()?;
                Some((name.to_string(), disabled))
            }
            _ => None,
        })
        .collect()
}

/// New Project in the File menu and the +, which list the same: one entry, which picks a folder
/// on this Mac, whatever other host the pool has.
#[gpui_kit::test]
fn new_project_is_this_macs_alone_whatever_hosts_the_pool_has(cx: &mut TestAppContext) {
    let (_, _shell) = shell_with(&[], cx);
    let this = [("New Project".to_owned(), false)];
    assert_eq!(new_projects(), this);
    cx.update(|cx| hosts::set_members(cx, vec![Member::unreachable(key(6), "Studio")]));
    cx.run_until_parked();
    assert_eq!(new_projects(), this, "none for the member, online or not");
}

/// A project is added on this Mac through its own service, and one the member holds is listed as
/// its service lists it; Remove Project takes each off its host through that host's service.
#[gpui_kit::test]
fn a_project_is_added_here_and_removed_from_each_host_through_its_own_service(
    cx: &mut TestAppContext,
) {
    let (here, there) = (
        repo("sidebar-add-here", &[("README.md", "hi\n")]),
        repo("sidebar-add-there", &[("README.md", "hi\n")]),
    );
    let (_, shell) = shell_with(&[], cx);
    serve_here("sidebar-add", &[], &scratch("sidebar-add-wt"), cx);
    let adding = shared(&shell, cx, |shared, cx| shared.add_project_at(here.clone(), true, cx));
    let ours = finished(adding, "added", cx).expect("added");
    cx.update(|cx| hosts::set_members(cx, vec![served_member(key(4), "Studio")]));
    let member = HostId::Member(key(4));
    let service = cx.read(|cx| Hosts::global(cx).get(&member).and_then(Host::workspace).cloned());
    let service = service.unwrap().client().unwrap();
    let theirs = service.add_project(&there).expect("the member adds it").project.key;
    let listed = |key: &Key, cx: &mut TestAppContext| {
        shell.read_with(cx, |shell, cx| shell.shared.read(cx).workspace.project_index(key).is_some())
    };
    until(cx, "the member's listed", |cx| listed(&theirs, cx));
    for (host, key) in [(HostId::This, &ours), (member, &theirs)] {
        let removing = shared(&shell, cx, |shared, cx| shared.remove_project(key, cx));
        assert_eq!(finished(removing, "removed", cx), Ok(()));
        assert!(!listed(key, cx), "no longer on {host:?}");
    }
}
