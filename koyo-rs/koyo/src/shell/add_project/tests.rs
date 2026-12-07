//! Adding a project on another host through the dialog that takes its path: what the host says
//! as it refuses a folder in no repository, the dialog staying; a repository listed and selected
//! under the host as the dialog closes; `~` the host's home as the host says it. And this
//! machine's row still picking a folder.

use std::path::{Path, PathBuf};

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext};
use koyo_gateway_control::DeviceId;
use koyo_workspace_control::Request;

use super::AddProjectDialog;
use crate::hosts::{self, Member};
use crate::modal;
use crate::place::{HostId, Seat};
use crate::shell::Shell;
use crate::test_support::{click, repo, shell_with};
use crate::workspace_service::stand_in::{StandIn, keeping, reach_here, served_member, until};

fn key(byte: u8) -> DeviceId {
    DeviceId::from_bytes([byte; 32])
}

/// Asks to add a project on `host`, as its section's row does, and the dialog that opened.
fn open_on(
    (window, shell): (AnyWindowHandle, &Entity<Shell>),
    host: HostId,
    cx: &mut TestAppContext,
) -> Entity<AddProjectDialog> {
    (cx.update_window(window, |_, window, cx| {
        shell.update(cx, |shell, cx| shell.add_project(host, window, cx));
    }))
    .unwrap();
    until(cx, "the dialog", |cx| cx.read(modal::current::<AddProjectDialog>).is_some());
    cx.read(modal::current::<AddProjectDialog>).unwrap()
}

/// Types `path` in the dialog and presses Add.
fn add(dialog: &Entity<AddProjectDialog>, path: &str, cx: &mut TestAppContext) {
    let over = cx.read(modal::window).unwrap();
    (cx.update_window(over, |_, window, cx| {
        dialog.update(cx, |dialog, cx| {
            dialog.path.update(cx, |field, cx| field.set_value(path, window, cx));
            dialog.add(window, cx);
        });
    }))
    .unwrap();
}

/// The main checkout of the project selected on the host that acts for it.
fn selected(shell: &Entity<Shell>, cx: &TestAppContext) -> Option<Seat> {
    cx.read(|cx| shell.read(cx).workspace.project().map(|project| project.first_part().seat.clone()))
}

#[gpui_kit::test]
fn a_members_dialog_says_what_the_host_refused_and_lists_and_selects_what_it_added(
    cx: &mut TestAppContext,
) {
    let there = repo("add-on-member", &[("README.md", "hi\n")]);
    let (window, shell) = shell_with(&[], cx);
    cx.update(|cx| hosts::set_members(cx, vec![served_member(key(7), "Studio")]));
    let member = HostId::Member(key(7));
    let dialog = open_on((window, &shell), member, cx);
    assert!(!cx.did_prompt_for_paths(), "no folder of another machine is picked");

    add(&dialog, "/", cx);
    until(cx, "the host's refusal", |cx| dialog.read_with(cx, |dialog, _| dialog.refused.is_some()));
    let said = koyo_git::Repo::open(Path::new("/")).unwrap_err().message;
    let refused = dialog.read_with(cx, |dialog, _| dialog.refused.clone());
    assert_eq!(refused.as_deref(), Some(said.as_str()), "in the host's own words");
    assert!(cx.read(modal::current::<AddProjectDialog>).is_some(), "the dialog stays");

    add(&dialog, &format!(" {} ", there.display()), cx);
    until(cx, "the dialog gone", |cx| cx.read(modal::current::<AddProjectDialog>).is_none());
    let added = Seat {
        host: member,
        path: there,
    };
    assert_eq!(selected(&shell, cx), Some(added.clone()), "selected");
    let listed = cx.read(|cx| {
        let workspace = &shell.read(cx).workspace;
        (workspace.projects.iter()).map(|project| project.first_part().seat.clone()).collect::<Vec<_>>()
    });
    assert_eq!(listed, [added], "listed, held by the host");
}

#[gpui_kit::test]
fn a_path_from_home_is_the_hosts_home_never_this_macs(cx: &mut TestAppContext) {
    let (host, connect) = StandIn::serve(keeping(&[]));
    let (window, shell) = shell_with(&[], cx);
    let member = Member {
        workspace: connect,
        ..Member::unreachable(key(8), "Studio")
    };
    cx.update(|cx| hosts::set_members(cx, vec![member]));
    let on = HostId::Member(key(8));
    let dialog = open_on((window, &shell), on, cx);
    add(&dialog, "~/src/app", cx);
    until(cx, "the dialog gone", |cx| cx.read(modal::current::<AddProjectDialog>).is_none());
    let path = PathBuf::from("/home/me/src/app");
    let asked = host.asked();
    let facts = asked.iter().position(|request| *request == Request::HostFacts);
    let added = (asked.iter()).position(|request| *request == Request::AddProject { path: path.clone() });
    assert!(facts.is_some() && facts < added, "the host's home, asked of it: {asked:?}");
    assert_eq!(selected(&shell, cx), Some(Seat { host: on, path }));
}

#[gpui_kit::test]
fn this_macs_row_picks_a_folder_and_adds_it_on_this_mac(cx: &mut TestAppContext) {
    let app = repo("add-on-this-mac", &[("README.md", "hi\n")]);
    let (host, client) = StandIn::start(keeping(&[]));
    let (window, shell) = shell_with(&[], cx);
    cx.update(|cx| reach_here(client, cx));
    click(window, "sidebar-add-project", cx);
    assert!(cx.did_prompt_for_paths(), "a folder picked");
    assert!(cx.read(modal::current::<AddProjectDialog>).is_none(), "no path typed");
    cx.simulate_path_prompt_response(|_| Some(vec![app.clone()]));
    until(cx, "the project added", |cx| selected(&shell, cx).is_some());
    assert_eq!(selected(&shell, cx), Some(Seat::here(&app)));
    assert_eq!(host.asked().first(), Some(&Request::AddProject { path: app }));
}
