//! New Worktree's **On** (`docs/hosts.md` 6.4): the pool's hosts, this Mac first and chosen, a
//! host that can't take work dimmed with why; and a worktree made on another host, its base read
//! on the host that has the project.

use std::path::{Path, PathBuf};

use gpui_kit::{AppContext as _, TestAppContext};
use koyo_gateway_control::{DeviceId, Service};
use koyo_workspace_control::{Bases, CreatedIn, Head, Listing, Ref, Request, Start};
use serde_json::Value;

use super::NewWorktreeDialog;
use crate::hosts::{self, Heard, Member};
use crate::modal;
use crate::model::BranchUnit;
use crate::place::{HostId, Key, Seat};
use crate::test_support::shell_on;
use crate::workspace_service::stand_in::{
    StandIn, checkout, keeping, listed_by_service, main_checkout, reach_here, until,
};

const THIS: DeviceId = DeviceId::from_bytes([1; 32]);
const BUILDBOX: DeviceId = DeviceId::from_bytes([2; 32]);
const MINI: DeviceId = DeviceId::from_bytes([3; 32]);

fn json(value: impl serde::Serialize) -> Value {
    serde_json::to_value(value).unwrap()
}

fn main_branch() -> Ref {
    Ref::Local {
        branch: "main".into(),
    }
}

/// How buildbox answers: it makes the worktree of the project known by `key` in `project`, at
/// `made`, and lists it there.
fn buildbox(key: Key, (project, made): (PathBuf, PathBuf)) -> (StandIn, Member) {
    let elsewhere = keeping(&[]);
    let fix = checkout(&made, Head::Branch("fix-login".into()), false);
    let listed = vec![main_checkout(&project), fix];
    let (stand_in, connect) = StandIn::serve(move |request| match request {
        Request::CreateWorktreeFrom { .. } => Ok(json(CreatedIn {
            project: koyo_workspace_control::Project {
                path: project.clone(),
                key: key.clone(),
                name: "project".into(),
            },
            worktree: listed[1].clone(),
        })),
        Request::FollowWorktrees { .. } | Request::ListWorktrees { .. } => Ok(json(Listing {
            worktrees: listed.clone(),
            user: None,
        })),
        other => elsewhere(other),
    });
    let member = Member {
        workspace: Box::new(connect),
        ..Member::unreachable(BUILDBOX, "buildbox")
    };
    (stand_in, member)
}

/// The project's host, this Mac, which lists `root`'s branches.
fn this_mac(root: &Path, cx: &mut TestAppContext) {
    let keeps = keeping(&[root]);
    let (_, client) = StandIn::start(move |request| match request {
        Request::ListBranches { .. } => Ok(json(Bases {
            branches: vec![main_branch()],
            default: Some(main_branch()),
            prefix: None,
            environments: Vec::new(),
        })),
        other => keeps(other),
    });
    cx.update(|cx| reach_here(client, cx));
}

#[gpui_kit::test]
fn on_offers_this_mac_first_and_chosen_and_makes_the_worktree_on_the_host_chosen(
    cx: &mut TestAppContext,
) {
    let (window, shell, root) = shell_on("new-worktree-on", cx);
    this_mac(&root, cx);
    listed_by_service(&shell, cx);
    let key = shell.read_with(cx, |shell, _| shell.workspace.projects[0].key.clone());
    let made = PathBuf::from("/work/project/fix-login");
    let (there, member) = buildbox(key.clone(), ("/work/project".into(), made.clone()));
    let pool = vec![member, Member::unreachable(MINI, "mini")];
    cx.update(|cx| {
        hosts::follow_pool(cx, Some((THIS, "Mac".to_owned())), pool);
        hosts::heard(cx, &HostId::Member(MINI), Service::Workspace, Heard::Failed);
    });

    let main = Seat::here(&root);
    let opened = shell.downgrade();
    cx.update_window(window, |_, window, cx| super::open(opened, (key.clone(), main), window, cx))
        .unwrap();
    until(cx, "the dialog", |cx| cx.read(modal::current::<NewWorktreeDialog>).is_some());
    let dialog = cx.read(modal::current::<NewWorktreeDialog>).unwrap();
    let (offered, on) = dialog.read_with(cx, |dialog, _| {
        let offered: Vec<_> = (dialog.hosts.iter())
            .map(|host| (host.id, host.name.clone(), host.why.clone()))
            .collect();
        (offered, dialog.on)
    });
    assert_eq!(
        offered,
        [
            (HostId::This, "This Mac".to_owned(), None),
            (HostId::Member(BUILDBOX), "buildbox".to_owned(), None),
            (HostId::Member(MINI), "mini".to_owned(), Some("Offline".to_owned())),
        ],
        "this Mac first, then by name, one that can't take work with why"
    );
    assert_eq!(on, HostId::This, "this Mac chosen");

    let read = |cx: &mut TestAppContext| dialog.read_with(cx, |dialog, _| dialog.project.is_some());
    until(cx, "the base read on this Mac", read);
    let over = cx.read(modal::window).unwrap();
    cx.update_window(over, |_, window, cx| {
        dialog.update(cx, |dialog, cx| {
            dialog.choose(HostId::Member(BUILDBOX), cx);
            (dialog.name).update(cx, |input, cx| input.set_value("fix login", window, cx));
            dialog.create(window, cx);
        });
    })
    .unwrap();
    let asked = Request::CreateWorktreeFrom {
        key,
        name: "fix login".into(),
        start: Start::NewBranch {
            base: main_branch(),
            prefix: None,
        },
        from: THIS,
        files: Vec::new(),
    };
    until(cx, "made on buildbox", |_| there.asked().contains(&asked));
    let shown = Seat {
        host: HostId::Member(BUILDBOX),
        path: made,
    };
    let seat = |cx: &mut TestAppContext| {
        shell.read_with(cx, |shell, _| shell.workspace.branch().map(BranchUnit::seat))
    };
    until(cx, "shown where it was made", |cx| seat(cx) == Some(shown.clone()));
}
