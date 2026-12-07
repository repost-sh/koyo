//! The sidebar's projects with other hosts in the pool (`docs/hosts.md` 6.1): every host's in one
//! list, under no heading; an offline host's projects kept in their space; New Project for each
//! host; and adding and removing a project on each host through its own workspace service.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use gpui_kit::{Entity, MenuItem, TestAppContext};
use koyo_gateway_control::DeviceId;

use crate::hosts::{self, Member};
use crate::place::{HostId, Key, Seat};
use crate::projects::AddProject;
use crate::settings;
use crate::shell::Shell;
use crate::test_support::{draw, drawn, repo, scratch, shell_with};
use crate::workspace_service::stand_in::{serve_here, served_member, until};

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
    shell.update(cx, |shell, cx| shell.take_projects(host, vec![project], cx));
    key
}

/// The hosts of the projects the sidebar lists in the space shown, in its order.
fn hosts_listed(shell: &Entity<Shell>, cx: &TestAppContext) -> Vec<Vec<HostId>> {
    cx.read(|cx| {
        let shell = shell.read(cx);
        (shell.space_projects(cx).into_iter())
            .map(|at| shell.workspace.projects[at].parts().map(|part| part.seat.host).collect())
            .collect()
    })
}

/// The sidebar lists every host's projects in one list, under no heading, dragged among them all.
#[gpui_kit::test]
fn the_sidebar_lists_every_hosts_projects_in_one_list_under_no_heading(cx: &mut TestAppContext) {
    let (here, there) = (
        repo("sidebar-hosts-here", &[("README.md", "hi\n")]),
        repo("sidebar-hosts-there", &[("README.md", "hi\n")]),
    );
    let (window, shell) = shell_with(&[&here], cx);
    cx.update(|cx| hosts::set_members(cx, vec![Member::unreachable(key(2), "Studio")]));
    let member = HostId::Member(key(2));
    listed_on(&shell, member, &there, cx);
    draw(window, cx);
    assert_eq!(hosts_listed(&shell, cx), [[HostId::This], [member]]);
    assert!(drawn(window, "sidebar-project-1", cx).is_some(), "the member's, in the same list");
    for heading in ["sidebar-host-This Mac", "sidebar-host-Studio"] {
        assert!(drawn(window, heading, cx).is_none(), "no {heading}");
    }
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
    shell.update(cx, |shell, cx| {
        shell.take_projects(HostId::This, vec![Seat::here(&here).stand_in_project()], cx);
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

/// The File menu's New Project entries, as the bar sets them: name, greyed, and the host each
/// adds on.
fn new_projects(cx: &mut TestAppContext) -> Vec<(String, bool, HostId)> {
    cx.update(|cx| {
        let file = (crate::bar(cx).into_iter()).find(|menu| menu.name.as_ref() == "File");
        (file.unwrap().items.into_iter())
            .filter_map(|item| match item {
                MenuItem::Action {
                    name,
                    action,
                    disabled,
                    ..
                } => {
                    let adds = action.as_any().downcast_ref::<AddProject>()?;
                    Some((name.to_string(), disabled, adds.0))
                }
                _ => None,
            })
            .collect()
    })
}

/// New Project… in the File menu and the +, which list the same: one entry, this Mac's, with no
/// other host; once there's a member, this Mac's first as ever, then the member's, greyed and
/// saying so while it's offline.
#[gpui_kit::test]
fn new_project_is_this_macs_alone_and_one_for_each_host_once_there_are_two(
    cx: &mut TestAppContext,
) {
    let (_, _shell) = shell_with(&[], cx);
    let this = ("New Project…".to_owned(), false, HostId::This);
    assert_eq!(new_projects(cx), std::slice::from_ref(&this));

    cx.update(|cx| hosts::set_members(cx, vec![Member::unreachable(key(6), "Studio")]));
    let member = HostId::Member(key(6));
    let on = ("New Project on Studio…".to_owned(), false, member);
    assert_eq!(new_projects(cx), [this.clone(), on]);

    cx.run_until_parked();
    let off = ("New Project on Studio (Offline)".to_owned(), true, member);
    assert_eq!(new_projects(cx), [this, off]);
}

#[gpui_kit::test]
fn a_project_is_added_and_removed_on_each_host_through_its_own_service(cx: &mut TestAppContext) {
    let (here, there) = (
        repo("sidebar-add-here", &[("README.md", "hi\n")]),
        repo("sidebar-add-there", &[("README.md", "hi\n")]),
    );
    let (_, shell) = shell_with(&[], cx);
    serve_here("sidebar-add", &[], &scratch("sidebar-add-wt"), cx);
    cx.update(|cx| hosts::set_members(cx, vec![served_member(key(4), "Studio")]));
    let member = HostId::Member(key(4));
    for (host, root) in [(HostId::This, &here), (member, &there)] {
        let adding = shell.update(cx, |shell, cx| shell.add_project_at(host, root.clone(), true, cx));
        let added = finished(adding, "added", cx).expect("added");
        let seat = Seat {
            host,
            path: root.clone(),
        };
        let on = shell.read_with(cx, |shell, _| shell.workspace.project_at(&seat));
        let listed = shell.read_with(cx, |shell, _| shell.workspace.project_index(&added));
        assert!(on.is_some() && on == listed, "the window lists it on {host:?}");
        let removing = shell.update(cx, |shell, cx| shell.remove_project(&added, cx));
        let removed = finished(removing, "removed", cx);
        assert_eq!(removed, Ok(()));
        let gone = shell.read_with(cx, |shell, _| shell.workspace.project_index(&added).is_none());
        assert!(gone, "and no longer on {host:?}");
    }
}
