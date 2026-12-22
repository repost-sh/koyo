use std::path::{Path, PathBuf};

use koyo_term_control::Status;
use koyo_workspace_control::{Code, Head, Removed, Terminal, WorktreeId};

use crate::{Host, failure, git, until};

/// A project with a linked worktree on the branch `side`, both the host's: the project's main
/// checkout, and the worktree's folder and id.
fn with_worktree(host: &Host) -> (PathBuf, PathBuf, WorktreeId) {
    let app = host.repo("app");
    host.client().add_project(&app).unwrap();
    let side = host.root.join("side");
    git(
        &app,
        &["worktree", "add", "-b", "side", side.to_str().unwrap()],
    );
    let id = id_of(host, &app, &side);
    (app, side, id)
}

/// The id of the checkout at `path` of `project`, as the host lists it.
fn id_of(host: &Host, project: &Path, path: &Path) -> WorktreeId {
    let listing = host.client().worktrees(project).unwrap();
    let listed = (listing.worktrees.into_iter()).find(|worktree| worktree.path == path);
    listed.unwrap().id
}

fn branches(repo: &Path) -> String {
    git(repo, &["branch", "--list", "--format=%(refname:short)"])
}

#[test]
fn a_removal_stops_what_runs_in_the_worktree_removes_it_and_tells_its_followers() {
    let host = Host::new();
    let (app, side, id) = with_worktree(&host);
    let terminals = host.terminal_daemon();
    terminals.run("server", &side, &app);
    terminals.run("shell", &app, &app);
    let (notices, _following) = host.client().follow_worktrees(&app).unwrap();

    let inspected = host.client().inspect_worktree(&app, &id).unwrap();
    assert_eq!(inspected.loss.head, Head::Branch("side".into()));
    assert!(inspected.loss.changes.is_empty());
    assert_eq!(inspected.loss.unmerged, 0);
    assert_eq!(
        inspected.terminals,
        vec![Terminal {
            title: "server".into(),
            status: Status::Prompt,
            reason: String::new(),
            chat: None,
        }],
        "only what runs in the worktree"
    );

    let removed = host.client().remove_worktree(&app, &id, inspected.loss, true);
    assert_eq!(removed.unwrap(), Removed { branch_kept: None });
    assert_eq!(terminals.closed(), ["server"], "its terminal stopped, the other ran on");
    assert!(!side.exists(), "the folder went");
    assert_eq!(branches(&app), "main\n", "the branch went with it");
    let after = until(&notices, |followed| followed.worktrees.len() == 1);
    assert_eq!(after.worktrees[0].path, app);
}

#[test]
fn a_removal_that_would_lose_more_than_was_shown_is_refused_and_stops_nothing() {
    let host = Host::new();
    let (app, side, id) = with_worktree(&host);
    let terminals = host.terminal_daemon();
    terminals.run("server", &side, &app);
    let shown = host.client().inspect_worktree(&app, &id).unwrap().loss;
    std::fs::write(side.join("notes.txt"), "not committed").unwrap();

    let refused = host.client().remove_worktree(&app, &id, shown.clone(), true);
    assert_eq!(failure(refused.unwrap_err()), Code::Refused);
    assert!(terminals.closed().is_empty(), "nothing stopped");
    assert!(side.join("notes.txt").exists(), "nothing removed");

    let main = id_of(&host, &app, &app);
    let main = host.client().remove_worktree(&app, &main, shown, false);
    assert_eq!(failure(main.unwrap_err()), Code::Invalid, "the main checkout stays");
    let elsewhere = host.repo("elsewhere");
    host.client().add_project(&elsewhere).unwrap();
    let theirs = id_of(&host, &elsewhere, &elsewhere);
    let other = host.client().inspect_worktree(&app, &theirs);
    assert_eq!(failure(other.unwrap_err()), Code::NotFound, "another project's");
    assert!(terminals.closed().is_empty());

    let now = host.client().inspect_worktree(&app, &id).unwrap().loss;
    assert_eq!(now.changes, ["notes.txt"]);
    let removed = host.client().remove_worktree(&app, &id, now, false).unwrap();
    assert_eq!(removed, Removed { branch_kept: None });
    assert_eq!(terminals.closed(), ["server"]);
    assert!(!side.exists());
    assert_eq!(branches(&app), "main\nside\n", "the branch kept, as asked");
}

#[test]
fn with_no_terminal_daemon_nothing_runs_in_a_worktree_and_it_is_removed_all_the_same() {
    let host = Host::new();
    let (app, side, id) = with_worktree(&host);
    let inspected = host.client().inspect_worktree(&app, &id).unwrap();
    assert!(inspected.terminals.is_empty());
    host.client()
        .remove_worktree(&app, &id, inspected.loss, false)
        .unwrap();
    assert!(!side.exists());
    let gone = host.client().inspect_worktree(&app, &id);
    assert_eq!(failure(gone.unwrap_err()), Code::NotFound, "its id went with it");
}

#[test]
fn a_removal_goes_only_once_its_terminals_stopped_and_not_at_all_when_one_wont() {
    let host = Host::new();
    let (app, side, id) = with_worktree(&host);
    let terminals = host.terminal_daemon();
    terminals.run("server", &side, &app);
    let loss = host.client().inspect_worktree(&app, &id).unwrap().loss;

    terminals.refuse_closing();
    let refused = host.client().remove_worktree(&app, &id, loss.clone(), true);
    assert_eq!(failure(refused.unwrap_err()), Code::Internal);
    assert!(side.exists(), "nothing removed");
    assert_eq!(branches(&app), "main\nside\n");

    let held = terminals.hold_closing();
    let removing = std::thread::spawn({
        let client = host.another();
        move || client.remove_worktree(&app, &id, loss, true)
    });
    assert_eq!(held.asked.recv().unwrap(), "server");
    assert!(side.exists(), "still there while its terminal stops");
    held.go.send(()).unwrap();
    let removed = removing.join().unwrap().unwrap();
    assert_eq!(removed, Removed { branch_kept: None });
    assert_eq!(terminals.closed(), ["server"]);
    assert!(!side.exists());
}
