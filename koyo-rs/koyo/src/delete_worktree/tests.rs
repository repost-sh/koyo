//! Deleting a worktree through a stand-in of its host: the dialog names what the host said runs
//! in it and would be lost, and the copies parked elsewhere that go too, and deleting hands the
//! host back what the person was shown.

use gpui_kit::{AppContext as _, TestAppContext};
use koyo_gateway_control::DeviceId;
use koyo_term_control::Status;
use koyo_workspace_control::{
    Code, Copies, Failure, Head, Inspected, Listing, Loss, Removed, Request, Terminal,
};
use serde_json::Value;

use super::{DeleteWorktreeDialog, open};
use crate::hosts::{self, Member};
use crate::modal;
use crate::test_support::shell_on;
use crate::workspace_service::stand_in::{StandIn, checkout, main_checkout, reach_here, until};

fn json(value: impl serde::Serialize) -> Value {
    serde_json::to_value(value).unwrap()
}

#[gpui_kit::test]
fn the_dialog_says_what_the_host_said_and_deleting_hands_it_back(cx: &mut TestAppContext) {
    let (window, shell, root) = shell_on("delete-through-host", cx);
    let side = root.with_file_name("delete-through-host-side");
    let shown = Loss {
        head: Head::Branch("side".into()),
        tip: "1111".into(),
        changes: Vec::new(),
        ignored: vec!["target/".into()],
        unmerged: 0,
        made_here: true,
    };
    let listed = vec![main_checkout(&root), checkout(&side, shown.head.clone(), false)];
    let (inspected, worktree) = (shown.clone(), listed[1].id.clone());
    let (mini, studio) = (DeviceId::from_bytes([2; 32]), DeviceId::from_bytes([3; 32]));
    cx.update(|cx| {
        let members = vec![Member::unreachable(mini, "mini"), Member::unreachable(studio, "studio")];
        hosts::set_members(cx, members);
    });
    let (host, client) = StandIn::start(move |request| match request {
        Request::InspectWorktree { .. } => Ok(json(Inspected {
            loss: inspected.clone(),
            terminals: vec![Terminal {
                name: "server".into(),
                status: Status::Running,
                reason: "command running".into(),
                chat: None,
            }],
        })),
        Request::WorktreeCopies { .. } => Ok(json(Copies {
            parked: vec![mini],
            owed: vec![studio],
        })),
        Request::RemoveWorktree { .. } => Ok(json(Removed { branch_kept: None })),
        Request::ListWorktrees { .. } => Ok(json(Listing {
            worktrees: listed.clone(),
            user: None,
        })),
        other => Err(Failure::new(Code::Invalid, format!("not for this stand-in: {other:?}"))),
    });
    cx.update(|cx| reach_here(client, cx));
    let weak = shell.downgrade();
    let (project, doomed) = (crate::place::Seat::here(&root), (worktree.clone(), side));
    cx.update(|cx| open(weak, project, doomed, window, cx));
    until(cx, "the dialog", |cx| cx.read(modal::current::<DeleteWorktreeDialog>).is_some());
    let dialog = cx.read(modal::current::<DeleteWorktreeDialog>).unwrap();
    let said = cx.read(|cx| {
        let dialog = dialog.read(cx);
        (dialog.terminals.clone(), dialog.delete_branch, dialog.copies.clone())
    });
    assert_eq!(said.0, ["server (running, command running)"], "what runs in it, as the host said");
    assert!(said.1, "its branch goes along, as nothing goes with it");
    assert_eq!(
        said.2,
        ["Its copy on mini goes too.", "studio is offline. Its copy goes when it's back."],
        "the copies parked elsewhere, as the host said"
    );
    let inspected = Request::InspectWorktree {
        project: root.clone(),
        worktree: worktree.clone(),
    };
    let copies = Request::WorktreeCopies {
        project: root.clone(),
        worktree: worktree.clone(),
    };
    let asked = host.asked();
    assert!(
        asked.len() == 2 && asked.contains(&inspected) && asked.contains(&copies),
        "the worktree named by its id: {asked:?}"
    );

    let over = cx.read(modal::window).unwrap();
    (cx.update_window(over, |_, window, cx| {
        dialog.update(cx, |dialog, cx| dialog.delete(window, cx));
    }))
    .unwrap();
    let removed = Request::RemoveWorktree {
        project: root,
        worktree,
        loss: shown,
        delete_branch: true,
    };
    until(cx, "the host asked to delete it", |_| host.asked().contains(&removed));
    until(cx, "the dialog gone", |cx| cx.read(modal::current::<DeleteWorktreeDialog>).is_none());
}
