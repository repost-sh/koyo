//! The sidebar's sections of hosts (`docs/remote.md` 10.5): none with no other host in the pool,
//! one a host once there is, headed by its name and how it stands; a host's projects under its
//! own, moving among its own alone; an offline host's projects kept in their space; and adding
//! and removing a project on each host through its own workspace service.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use gpui_kit::{Entity, MenuItem, TestAppContext};
use koyo_gateway_control::{Behind, DeviceId};

use crate::hosts::{self, Member};
use crate::modal;
use crate::place::{HostId, WorktreeId};
use crate::projects::AddProject;
use crate::settings;
use crate::shell::Shell;
use crate::shell::add_project::AddProjectDialog;
use crate::shell::spaces::{Adding, HostSection};
use crate::test_support::{click, drawn, repo, scratch, shell_with};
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

fn sections(shell: &Entity<Shell>, cx: &TestAppContext) -> Vec<HostSection> {
    cx.read(|cx| shell.read(cx).host_sections(cx))
}

fn heading(section: &HostSection) -> Option<(&str, Option<&str>)> {
    (section.heading.as_ref()).map(|(name, state)| (name.as_str(), state.as_deref()))
}

/// `host`'s project at `root`, added to the window as its host listed it, in the space shown.
fn listed_on(shell: &Entity<Shell>, host: HostId, root: &Path, cx: &mut TestAppContext) -> WorktreeId {
    let id = WorktreeId {
        host,
        path: root.to_owned(),
    };
    shell.update(cx, |shell, cx| shell.take_projects(host, vec![id.clone()], cx));
    id
}

#[gpui_kit::test]
fn the_sidebar_heads_a_section_a_host_once_the_pool_has_another_and_says_how_each_stands(
    cx: &mut TestAppContext,
) {
    let root = repo("sidebar-hosts", &[("README.md", "hi\n")]);
    let (_, shell) = shell_with(&[&root], cx);
    let alone = sections(&shell, cx);
    assert_eq!(alone.len(), 1);
    assert_eq!(heading(&alone[0]), None, "with no other host, no heading");

    cx.update(|cx| hosts::set_members(cx, vec![Member::unreachable(key(1), "Studio")]));
    cx.run_until_parked();
    let both = sections(&shell, cx);
    let headings: Vec<_> = both.iter().map(heading).collect();
    assert_eq!(headings, [Some(("This Mac", None)), Some(("Studio", Some("Offline")))]);
    assert_eq!(both[0].projects.len(), 1, "this machine's project under its own");
    assert!(both[1].projects.is_empty());


    let mut behind = Member::unreachable(key(1), "Studio");
    behind.behind = Some(Behind::ThisDevice {
        needs: "1.9".parse().unwrap(),
    });
    cx.update(|cx| hosts::set_members(cx, vec![behind]));
    let state = sections(&shell, cx).into_iter().nth(1).and_then(|section| section.heading);
    assert_eq!(state.and_then(|(_, state)| state).as_deref(), Some("Needs Koyo 1.9 or later"));
}

#[gpui_kit::test]
fn a_hosts_projects_sit_under_its_section_and_move_among_its_own_alone(cx: &mut TestAppContext) {
    let (here, there) = (
        repo("sidebar-hosts-here", &[("README.md", "hi\n")]),
        repo("sidebar-hosts-there", &[("README.md", "hi\n")]),
    );
    let (_, shell) = shell_with(&[&here], cx);
    cx.update(|cx| hosts::set_members(cx, vec![Member::unreachable(key(2), "Studio")]));
    let member = HostId::Member(key(2));
    let theirs = listed_on(&shell, member, &there, cx);
    let both = sections(&shell, cx);
    let hosts_of = |section: &HostSection| {
        shell.read_with(cx, |shell, _| {
            (section.projects.iter())
                .map(|&at| shell.workspace.projects[at].id.host)
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(hosts_of(&both[0]), [HostId::This]);
    assert_eq!(hosts_of(&both[1]), [member]);
    let theirs_at = shell.read_with(cx, |shell, _| shell.workspace.project_index(&theirs));
    assert_eq!(both[1].projects, [theirs_at.unwrap()], "dragged, it moves among these alone");
    assert_ne!(
        crate::shell::List::Projects(HostId::This),
        crate::shell::List::Projects(member),
        "each host's projects are a list of their own to drag along"
    );
}

#[gpui_kit::test]
fn an_offline_hosts_projects_stay_in_their_space_under_its_section_saying_offline(
    cx: &mut TestAppContext,
) {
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
        let here = WorktreeId::here(&here);
        shell.take_projects(HostId::This, vec![here], cx);
    });
    let kept = cx.read(|cx| {
        (settings::get(cx).spaces.iter()).any(|space| space.projects.contains(&theirs))
    });
    assert!(kept, "a host that didn't answer keeps its projects in their space");
    let away = sections(&shell, cx).into_iter().nth(1).unwrap();
    assert_eq!(heading(&away), Some(("Away", Some("Offline"))));
    assert_eq!(away.projects.len(), 1, "its project still listed under it");
}

/// Where a host's section lists no project it offers adding one on the host, this machine's as
/// the sidebar always did; while the host is offline that row says so, and opens nothing.
#[gpui_kit::test]
fn a_section_with_no_project_offers_adding_one_unless_its_host_is_offline(
    cx: &mut TestAppContext,
) {
    let (window, shell) = shell_with(&[], cx);
    cx.update(|cx| hosts::set_members(cx, vec![Member::unreachable(key(5), "Away")]));
    let rows = |cx: &TestAppContext| {
        (sections(&shell, cx).iter())
            .map(|section| (section.projects.len(), section.adding.label()))
            .collect::<Vec<_>>()
    };
    assert_eq!(rows(cx), [(0, "Add project"), (0, "Add project")]);
    assert!(drawn(window, "sidebar-add-project", cx).is_some(), "this machine's, as it was");

    cx.run_until_parked();
    let away = sections(&shell, cx).into_iter().nth(1).unwrap();
    assert_eq!(heading(&away), Some(("Away", Some("Offline"))));
    assert_eq!(away.adding, Adding::Offline);
    assert_eq!(rows(cx)[1], (0, "Can't add while offline"));
    click(window, "sidebar-add-project-Away", cx);
    let opened = cx.read(modal::current::<AddProjectDialog>);
    assert!(opened.is_none(), "an offline host's row opens no dialog");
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
        let added = finished(adding, "added", cx);
        assert_eq!(added.as_deref(), Ok(root.as_path()), "added on {host:?}");
        let id = WorktreeId {
            host,
            path: root.clone(),
        };
        let on = shell.read_with(cx, |shell, _| shell.workspace.project_index(&id).is_some());
        assert!(on, "the window lists it on {host:?}");
        let removing = shell.update(cx, |shell, cx| shell.remove_project(&id, cx));
        let removed = finished(removing, "removed", cx);
        assert_eq!(removed, Ok(()));
        let gone = shell.read_with(cx, |shell, _| shell.workspace.project_index(&id).is_none());
        assert!(gone, "and no longer on {host:?}");
    }
}
