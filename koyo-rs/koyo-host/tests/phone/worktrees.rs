//! New Worktree and Delete through the phone, against a host's own workspace service: what a
//! project's new worktrees start from and where they go, in a folder named after its remote as
//! the host names it, the branch and folder a name makes, one made so on a new branch from the
//! default and listed in the pool's list as the host's follow hears it, what deleting it loses, a
//! delete that would lose more than the person was shown refused, and deleting it, gone from the
//! list with its branch.

use std::fs;

use koyo_phone::{Answer, NewWorktree, On, PhoneError, Project, Request, Update};
use koyo_workspace_control::{Head, Prefix, Ref, Start, WorktreeId};

use super::{TestPhone, host, repository, started};

#[test]
fn a_phone_makes_a_worktree_of_a_hosts_project_and_deletes_it_as_the_mac_does() {
    let alpha = started("worktrees");
    let worktrees = alpha.root().join("w");
    alpha.worktrees_in(&worktrees).unwrap();
    let project = alpha.root().join("app-checkout");
    repository(&project).unwrap();
    let remote = ["remote", "add", "origin", "https://example.com/team/app.git"];
    host::git(&project, &remote).unwrap();
    alpha.add_project(&project).unwrap();
    let phone = TestPhone::new();
    phone.join(&alpha);
    let host = alpha.device().unwrap();
    assert_eq!(phone.phone().request(Request::Projects { host }), Ok(Answer::Done));
    let app = phone.until("the host's project in the pool's list", |update| {
        listed_with(update, &project)
    });
    let asked = Request::Branches {
        host,
        project: project.clone(),
        prefix: Prefix::None,
    };
    let Ok(Answer::Branches(bases)) = phone.phone().request(asked) else {
        panic!("the branches weren't answered");
    };
    let main = Ref::Local {
        branch: "main".into(),
    };
    assert_eq!(bases.default.as_ref(), Some(&main));
    assert_eq!(bases.folder, worktrees.join("app"), "named after its remote, not its folder");
    let start = Start::NewBranch {
        base: main,
        prefix: bases.prefix.clone(),
    };
    let preview = Request::Preview {
        name: "Fix login".into(),
        start: start.clone(),
        folder: Some(bases.folder.clone()),
    };
    let Ok(Answer::Preview(Some(preview))) = phone.phone().request(preview) else {
        panic!("what the name makes wasn't answered");
    };

    let new = NewWorktree {
        host,
        project: project.clone(),
        key: app.key,
        project_name: app.name,
        name: "Fix login".into(),
        start,
        on: On::Host,
    };
    let made = phone.phone().request(Request::CreateWorktree(new));
    let Ok(Answer::Created(made)) = made else {
        panic!("a new worktree was answered {made:?}");
    };
    assert_eq!(made.host, host);
    assert_eq!(made.checkout.path, worktrees.join("app/fix-login"));
    assert_eq!(made.checkout.head, Head::Branch("fix-login".into()));
    assert_eq!(Some(&made.checkout.path), preview.folder.as_ref(), "where the preview said");
    assert_eq!(made.checkout.head.branch(), Some(preview.branch.as_str()));
    let id = made.checkout.id.clone();
    phone.until("the new worktree in the pool's list", |update| listed(update, &id).filter(|on| *on));

    let inspect = || Request::InspectWorktree {
        host,
        project: project.clone(),
        worktree: id.clone(),
    };
    let Ok(Answer::Inspected(shown)) = phone.phone().request(inspect()) else {
        panic!("what deleting loses wasn't answered");
    };
    assert_eq!(shown.said.changes, "Nothing uncommitted is lost.");
    assert!(shown.delete_branch, "its branch goes along, as nothing goes with it");
    fs::write(made.checkout.path.join("notes.txt"), "kept\n").unwrap();
    let delete = |loss| Request::DeleteWorktree {
        host,
        project: project.clone(),
        worktree: id.clone(),
        loss,
        delete_branch: true,
    };
    let refused = phone.phone().request(delete(shown.loss.clone()));
    assert!(
        matches!(refused, Err(PhoneError::Service { .. })),
        "a delete that loses more than was shown: {refused:?}"
    );
    assert!(made.checkout.path.join("notes.txt").exists(), "nothing deleted");

    let Ok(Answer::Inspected(shown)) = phone.phone().request(inspect()) else {
        panic!("what deleting loses wasn't answered again");
    };
    assert_eq!(shown.said.changes, "1 uncommitted change is lost");
    assert_eq!(shown.said.files, ["notes.txt"]);
    let deleted = phone.phone().request(delete(shown.loss));
    assert_eq!(deleted, Ok(Answer::Deleted { branch_kept: None }));
    assert!(!made.checkout.path.exists(), "its folder gone");
    phone.until("the worktree gone from the pool's list", |update| {
        listed(update, &id).filter(|on| !*on)
    });
}

/// The project of the pool's list `update` gives whose main checkout is `main`; none for
/// another update, or one without it.
fn listed_with(update: &Update, main: &std::path::Path) -> Option<Project> {
    let Update::Projects(projects) = update else {
        return None;
    };
    let mut projects = projects.iter();
    projects
        .find(|project| project.worktrees.iter().any(|worktree| worktree.checkout.path == main))
        .cloned()
}

/// Whether the pool's list `update` gives shows the worktree `id`; none for another update.
fn listed(update: &Update, id: &WorktreeId) -> Option<bool> {
    let Update::Projects(projects) = update else {
        return None;
    };
    let worktrees = projects.iter().flat_map(|project| &project.worktrees);
    Some(worktrees.map(|worktree| &worktree.checkout.id).any(|listed| listed == id))
}
