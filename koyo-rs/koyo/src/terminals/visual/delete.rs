//! Deleting a worktree with a terminal running in it (`docs/terminals.md` 5.5): its dialog
//! names the terminal, and confirming has the host stop it in the daemon before git takes the
//! folder. The host's workspace service is the check's own, served in its process over a store
//! of its own, listing the check's repository and asking the check's terminal daemon
//! (`docs/remote.md` 7.2).

use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use koyo_term_control::{
    Naming, OpenRequest, Place, Program, RequestBody, ResponseBody, Selector,
};
use koyo_gateway_control::GatewayDir;
use koyo_workspace_control::{Client, OwnWorkspace, WorkspaceDir};

use super::drive::{act, wait_until};
use crate::delete_worktree::DeleteWorktreeDialog;
use crate::hosts::Hosts;
use crate::modal;
use crate::place::{HostId, Seat};
use crate::projects::{DeleteWorktree, read_worktrees};
use crate::test_support::try_git;
use crate::visual::{Drawn, Result, checkout};

/// Has this machine's workspace service be one served in this process over a store in the
/// check's folder, listing `repo` and asking the terminal daemon at `terminals`, and reaching no
/// chats.
fn serve_here(drawn: &mut Drawn, repo: &Path, terminals: &Path) -> Result<()> {
    let dir = WorkspaceDir::at(checkout()?.join(super::OUT).join("workspace"));
    let _ = std::fs::remove_dir_all(dir.root());
    let release = env!("CARGO_PKG_VERSION");
    let gateway = GatewayDir::at(dir.root().join("gateway"));
    let never_run = koyo_workspaced::Own {
        program: "/nonexistent/koyo-workspaced".into(),
        words: Vec::new(),
    };
    let elsewhere = (terminals.to_owned(), dir.root().join("a.sock"), gateway);
    let connect = koyo_workspaced::in_process(&dir, elsewhere, never_run, release)
        .map_err(|error| format!("the check's workspace service didn't start: {error}"))?;
    let client = Client::over(connect, release);
    client.add_project(repo).map_err(|error| error.to_string())?;
    let facts = client.facts().map_err(|error| error.to_string())?;
    let own = OwnWorkspace::new(dir, || Command::new("/nonexistent/koyo-workspaced"));
    drawn.cx.update(|cx| {
        crate::workspace_service::told_facts(HostId::This, facts, cx);
        cx.global_mut::<Hosts>().use_own_workspace(Some((own, Arc::new(client))));
    });
    Ok(())
}

pub(super) fn delete(drawn: &mut Drawn, said: &mut Vec<String>) -> Result<()> {
    let shell = drawn.shell.clone();
    let repo = (drawn
        .cx
        .read(|cx| shell.read(cx).workspace.project().map(|p| p.first_part().seat.path.clone())))
    .ok_or("no project is selected")?;
    let made = repo.with_file_name("feat-gone");
    let _ = std::fs::remove_dir_all(&made);
    try_git(&repo, &["worktree", "prune"])?;
    let _ = try_git(&repo, &["branch", "-q", "-D", "feat-gone"]);
    let target = made.to_str().ok_or("the worktree's path isn't text")?;
    try_git(&repo, &["worktree", "add", "-q", "-b", "feat-gone", target])?;
    let gone = made.canonicalize().map_err(|error| error.to_string())?;
    let client = drawn.cx.update(|cx| {
        shell.update(cx, |shell, cx| {
            shell.show_worktrees(&repo, read_worktrees(&repo), cx);
            shell.own_terminals(cx)
        })
    });
    let program = ["/bin/sh", "-c", "echo serving; sleep 60"].map(str::to_owned);
    let open = OpenRequest::new(
        Place::worktree(Selector::Path(gone.clone())),
        Naming::Exactly("server".into()),
        Program::argv(program.to_vec()),
    );
    let own = client.ok_or("the app has no terminal client")?;
    serve_here(drawn, &repo, &own.daemon().dir().socket())?;
    match own.client.request(RequestBody::Open(open)) {
        Ok(ResponseBody::Opened { .. }) => {}
        other => return Err(format!("opening a terminal in the worktree: {other:?}")),
    }
    wait_until(drawn, "the worktree's terminal known to the app", |drawn| {
        Ok(has_terminals(drawn, &gone))
    })?;
    let id = drawn.cx.read(|cx| {
        let workspace = &shell.read(cx).workspace;
        let (project, branch) = workspace.unit_at(&Seat::here(&gone))?;
        Some(workspace.projects[project].branches[branch].id.clone())
    });
    act(drawn, Box::new(DeleteWorktree(id.ok_or("the worktree isn't listed")?)))?;
    wait_until(drawn, "the delete dialog saying what the host answered", |drawn| {
        let open = drawn.cx.read(modal::current::<DeleteWorktreeDialog>);
        Ok(open.is_some_and(|dialog| drawn.cx.read(|cx| dialog.read(cx).answered_yet())))
    })?;
    let dialog = (drawn.cx.read(modal::current::<DeleteWorktreeDialog>)).ok_or("no dialog")?;
    let window = drawn
        .cx
        .read(modal::window)
        .ok_or("the dialog has no window")?;
    let named = drawn
        .cx
        .read(|cx| dialog.read(cx).named_terminals().join(", "));
    if !named.starts_with("server (") {
        return Err(format!("the dialog named the terminals as {named:?}"));
    }
    (drawn.cx)
        .update_window(window, |_, window, cx| window.draw(cx).clear(cx))
        .map_err(|error| error.to_string())?;
    let image = (drawn.cx.capture_screenshot(window)).map_err(|error| error.to_string())?;
    let path = checkout()?.join(super::OUT).join("delete-worktree.png");
    image.save(&path).map_err(|error| error.to_string())?;
    said.push(format!("{}", path.display()));
    (drawn.cx)
        .update_window(window, |_, window, cx| {
            dialog.update(cx, |dialog, cx| dialog.confirm(window, cx));
        })
        .map_err(|error| error.to_string())?;
    wait_until(drawn, "the worktree gone with its terminal", |drawn| {
        Ok(!gone.exists() && !has_terminals(drawn, &gone))
    })?;
    let list = RequestBody::ListTerminals {
        worktree: None,
        status: None,
    };
    let Ok(ResponseBody::Terminals { terminals }) = own.client.request(list) else {
        return Err("the daemon didn't list its terminals".into());
    };
    let left = (terminals.iter()).any(|summary| {
        (summary.record.worktree.as_ref()).is_some_and(|worktree| worktree.path == gone)
    });
    if left {
        return Err("the deleted worktree's terminal is still in the daemon".into());
    }
    said.push(format!(
        "deleting the worktree named its terminal ({named}) and stopped it"
    ));
    Ok(())
}

fn has_terminals(drawn: &mut Drawn, worktree: &Path) -> bool {
    let shell = drawn.shell.clone();
    drawn.cx.read(|cx| shell.read(cx).has_terminals(&Seat::here(worktree)))
}
