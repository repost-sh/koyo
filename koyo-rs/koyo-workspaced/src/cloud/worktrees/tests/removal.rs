//! A worktree in a container removed (`docs/cloud.md` 3.2, E6, claim 8): its branches in the
//! server's repository, every one under its id and its own as itself while no other worktree on
//! the server has it checked out, fetched as they settle and before it's counted; what it would
//! lose counted against them; its container gone, its chats forgotten, and its branch kept, or
//! deleted when asked; and what a making that failed left removed with it.

use super::*;

/// The commit `name` names in the repository at `repository`; none when there's no such ref.
fn tip(repository: &Path, name: &str) -> Option<String> {
    let ran = Command::new("git")
        .args(["rev-parse", "--verify", "--quiet", name])
        .current_dir(repository)
        .output()
        .unwrap();
    ran.status.success().then(|| String::from_utf8_lossy(&ran.stdout).trim().to_owned())
}

/// A commit of its own on the branch the checkout `checkout` has checked out.
fn commit(checkout: &Path, message: &str) -> String {
    git(checkout, &["commit", "--quiet", "--allow-empty", "-m", message]);
    git(checkout, &["rev-parse", "HEAD"]).trim().to_owned()
}

/// Has the server's repository of `project` a `main`, as this Mac's, which new worktrees made on
/// the server start from.
fn with_main(server: &Server, project: &Path) {
    let main = git(&server.mac, &["rev-parse", "main"]);
    git(project, &["update-ref", "refs/heads/main", main.trim()]);
}

/// Waits for the ref `name` to be written in the repository at `repository`, under the folder
/// `under` of its refs, once `wake` has had it written: its commit.
fn written(repository: &Path, under: &str, name: &str, wake: impl FnOnce()) -> String {
    let (seen, changes) = crossbeam_channel::unbounded();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if let Ok(event) = event {
            drop(seen.send(event.paths));
        }
    })
    .unwrap();
    let folder = repository.join(under);
    fs::create_dir_all(&folder).unwrap();
    notify::Watcher::watch(&mut watcher, &folder, notify::RecursiveMode::Recursive).unwrap();
    wake();
    let at = folder.join(name);
    while !changes.recv_timeout(WAIT).unwrap().contains(&at) {}
    tip(repository, &format!("{under}/{name}")).unwrap()
}

#[test]
fn a_container_s_branches_reach_the_server_under_its_id_and_its_own_as_itself_alone() {
    let server = Server::new("cloud-branches");
    let (first, second) = ("monorepo-fix-login", "monorepo-docs");
    server.gate(second, "watch");
    let (project, fixing) = server.create_from_mac("fix-login", from_main(), &[]).unwrap();
    let fixing = server.until(&project, &fixing, running);
    with_main(&server, &project);
    let docs = server.client.create_worktree(&project, "docs", from_main()).unwrap();
    server.until(&project, &docs, running);
    let kept = |worktree: &Worktree, branch: &str| {
        tip(&project, &format!("refs/koyo/worktrees/{}/{branch}", worktree.id))
    };

    let tip_then = commit(&server.checkout(first), "f1");
    server.client.inspect_worktree(&project, &fixing.id).unwrap();
    assert_eq!(tip(&project, "refs/heads/fix-login"), Some(tip_then.clone()));
    assert_eq!(kept(&fixing, "fix-login"), Some(tip_then.clone()));
    assert_eq!(tip(&project, &format!("refs/koyo/removing/{}", fixing.id)), None);

    let checkout = server.checkout(second);
    git(&checkout, &["checkout", "--quiet", "--ignore-other-worktrees", "fix-login"]);
    let theirs = commit(&checkout, "d1");
    server.client.inspect_worktree(&project, &docs.id).unwrap();
    assert_eq!(kept(&docs, "fix-login"), Some(theirs));
    assert_eq!(tip(&project, "refs/heads/fix-login"), Some(tip_then), "another has it checked out");

    let under = format!("refs/koyo/worktrees/{}", docs.id);
    let mut spike = String::new();
    let fetched = written(&project, &under, "spike", || {
        spike = git(&checkout, &["commit-tree", "HEAD^{tree}", "-p", "HEAD", "-m", "s1"]);
        git(&checkout, &["branch", "spike", spike.trim()]);
        server.pass(&format!("{second}-watch"));
    });
    assert_eq!(fetched, spike.trim());
}

#[test]
fn removing_a_container_counts_against_the_server_s_repository_deletes_it_and_keeps_its_branch() {
    let server = Server::new("cloud-removal");
    let name = "monorepo-fix-login";
    let (project, made) = server.create_from_mac("fix-login", from_main(), &[]).unwrap();
    server.until(&project, &made, running);
    let checkout = server.checkout(name);
    commit(&checkout, "c1");
    commit(&checkout, "c2");
    let s1 = git(&checkout, &["commit-tree", "HEAD~1^{tree}", "-p", "HEAD~1", "-m", "s1"]);
    git(&checkout, &["branch", "spike", s1.trim()]);

    let inspected = server.client.inspect_worktree(&project, &made.id).unwrap();
    assert_eq!(inspected.loss.head, Head::Branch("fix-login".into()));
    assert_eq!((inspected.loss.unmerged, inspected.loss.made_here), (1, true), "spike holds c1");
    commit(&checkout, "c3");
    let refused = (server.client.remove_worktree(&project, &made.id, inspected.loss, false))
        .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "The worktree changed since you were asked. Look again before deleting it."
    );
    assert!(server.model.instances(WORKTREES).contains_key(name));

    let inspected = server.client.inspect_worktree(&project, &made.id).unwrap();
    assert_eq!(inspected.loss.unmerged, 2);
    let removed = server.client.remove_worktree(&project, &made.id, inspected.loss.clone(), false);
    assert_eq!(removed.unwrap().branch_kept, None);
    assert!(!server.model.instances(WORKTREES).contains_key(name));
    assert_eq!(tip(&project, "refs/heads/fix-login"), Some(inspected.loss.tip));
    let spike = format!("refs/koyo/worktrees/{}/spike", made.id);
    assert_eq!(tip(&project, &spike), Some(s1.trim().to_owned()));
    assert_eq!(*server.forgotten.lock(), [checkout.display().to_string()]);
    assert!(server.client.worktrees(&project).unwrap().worktrees.is_empty());

    with_main(&server, &project);
    let docs = server.client.create_worktree(&project, "docs", from_main()).unwrap();
    server.until(&project, &docs, running);
    commit(&server.checkout("monorepo-docs"), "d1");
    let inspected = server.client.inspect_worktree(&project, &docs.id).unwrap();
    assert_eq!(inspected.loss.unmerged, 1);
    let removed = server.client.remove_worktree(&project, &docs.id, inspected.loss, true);
    assert_eq!(removed.unwrap().branch_kept, None);
    assert_eq!(tip(&project, "refs/heads/docs"), None);
    assert_eq!(tip(&project, &format!("refs/koyo/worktrees/{}/docs", docs.id)), None);
    assert_eq!(tip(&project, &spike), Some(s1.trim().to_owned()));
}

#[test]
fn removing_a_worktree_whose_making_failed_leaves_nothing_of_it() {
    let server = Server::new("cloud-failed-removal");
    let name = "monorepo-fix-login";
    fs::write(server.root.join("fail-develop"), "").unwrap();
    let (project, made) = server.create_from_mac("fix-login", from_main(), &[".env"]).unwrap();
    let failed = server.until(&project, &made, |worktree| {
        matches!(worktree.container, Some(ContainerState::Failed { .. }))
    });
    let step = ContainerStep::Environment;
    assert!(matches!(failed.container, Some(ContainerState::Failed { step: at, .. }) if at == step));
    let makings = server.root.join("workspace/makings");
    let left = || fs::read_dir(&makings).map_or(0, Iterator::count);
    assert_eq!(left(), 1);
    assert!(!git(&project, &["for-each-ref", "refs/koyo/bases"]).is_empty());

    let inspected = server.client.inspect_worktree(&project, &made.id).unwrap();
    assert_eq!(inspected.loss.head, Head::Branch("fix-login".into()));
    assert_eq!(inspected.loss.unmerged, 0);
    let removed = server.client.remove_worktree(&project, &made.id, inspected.loss, true);
    assert_eq!(removed.unwrap().branch_kept, None);

    assert!(server.client.worktrees(&project).unwrap().worktrees.is_empty());
    assert_eq!(left(), 0);
    assert_eq!(git(&project, &["for-each-ref", "refs/koyo"]), "");
    assert!(!server.model.instances(WORKTREES).contains_key(name));
    let gone = server.client.inspect_worktree(&project, &made.id).unwrap_err();
    assert_eq!(gone.to_string(), format!("{} has no worktree {}.", project.display(), made.id));
}
