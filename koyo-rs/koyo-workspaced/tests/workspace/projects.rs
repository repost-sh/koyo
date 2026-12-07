use std::path::{Path, PathBuf};

use crossbeam_channel::Receiver;
use koyo_workspace_control::{Code, Head, Key, Notice, Project, WorkspaceDir};

use crate::{Host, WAIT, failure, git};

/// Each project's main checkout and name, in order.
fn named(projects: &[Project]) -> Vec<(PathBuf, String)> {
    (projects.iter())
        .map(|project| (project.path.clone(), project.name.clone()))
        .collect()
}

fn project(path: &Path, name: &str) -> (PathBuf, String) {
    (path.to_owned(), name.to_owned())
}

#[test]
fn projects_are_added_by_their_main_checkout_in_order_and_kept_across_a_restart() {
    let host = Host::new();
    let alpha = host.repo("alpha");
    let beta = host.repo("beta");
    let linked = host.root.join("alpha-linked");
    git(
        &alpha,
        &["worktree", "add", "-b", "side", linked.to_str().unwrap()],
    );
    std::fs::create_dir_all(linked.join("deep")).unwrap();

    let added = host.client.add_project(&linked.join("deep")).unwrap();
    assert_eq!(named(&[added.project]), [project(&alpha, "alpha")]);
    assert_eq!(added.worktrees.len(), 2);
    assert_eq!(added.user, None);
    host.client.add_project(&beta).unwrap();
    host.client.add_project(&alpha).unwrap();
    let both = host.client.projects().unwrap();
    assert_eq!(named(&both), [project(&alpha, "alpha"), project(&beta, "beta")]);

    host.restart();
    assert_eq!(host.client.projects().unwrap(), both, "with the keys minted for them");
    host.client.remove_project(&alpha).unwrap();
    host.client.remove_project(&alpha).unwrap();
    host.restart();
    assert_eq!(host.client.projects().unwrap(), both[1..]);

    let relative = host.client.add_project(Path::new("alpha")).unwrap_err();
    assert_eq!(failure(relative), Code::Invalid);
    let outside = host.client.add_project(Path::new("/")).unwrap_err();
    assert_eq!(failure(outside), Code::Git, "/ is in no repository");
}

/// The host's projects as `notices` next tells them.
fn told(notices: &Receiver<Notice>) -> Vec<Project> {
    match notices.recv_timeout(WAIT) {
        Ok(Notice::Projects(projects)) => projects,
        other => panic!("not the host's projects: {other:?}"),
    }
}

/// The host's projects as `notices` next tells them, a followed project's worktrees skipped.
fn told_skipping_worktrees(notices: &Receiver<Notice>) -> Vec<Project> {
    loop {
        match notices.recv_timeout(WAIT) {
            Ok(Notice::Projects(projects)) => return projects,
            Ok(Notice::Worktrees(_)) => {}
            other => panic!("not the host's projects: {other:?}"),
        }
    }
}

#[test]
fn a_connection_following_the_projects_hears_each_one_another_adds_or_removes() {
    let host = Host::new();
    let alpha = host.repo("alpha");
    let beta = host.repo("beta");
    host.client.add_project(&alpha).unwrap();
    let other = host.client();
    let notices = other.subscribe();
    assert_eq!(
        named(&other.follow_projects().unwrap()),
        [project(&alpha, "alpha")]
    );

    host.client.add_project(&alpha).unwrap();
    host.client.add_project(&beta).unwrap();
    let both = [project(&alpha, "alpha"), project(&beta, "beta")];
    assert_eq!(named(&told(&notices)), both, "an add changing nothing tells nothing");
    host.client.remove_project(&alpha).unwrap();
    host.client.remove_project(&alpha).unwrap();
    host.client.remove_project(&beta).unwrap();
    assert_eq!(named(&told(&notices)), [project(&beta, "beta")]);
    assert_eq!(told(&notices), Vec::new(), "nor a removal changing nothing");
}

#[test]
fn a_project_is_known_by_its_remote_in_any_form_or_else_by_a_key_the_host_minted() {
    let host = Host::new();
    let https = host.repo("https");
    git(&https, &["remote", "add", "origin", "https://github.com/Owner/App.git"]);
    let scp = host.repo("scp");
    git(&scp, &["remote", "add", "fork", "git@github.com:me/app.git"]);
    git(&scp, &["remote", "add", "origin", "git@github.com:owner/app"]);
    let short = host.repo("short");
    git(&short, &["config", "url.https://github.com/.insteadOf", "gh:"]);
    git(&short, &["remote", "add", "origin", "gh:owner/app"]);
    let alone = host.repo("alone");
    let local = host.clone("local");
    let bare = host.root.join("local.git");
    for path in [&https, &scp, &short, &alone, &local, &bare] {
        host.client.add_project(path).unwrap();
    }

    let projects = host.client.projects().unwrap();
    let app = Key::Remote {
        remote: "github.com/owner/app".into(),
    };
    for remote in &projects[..3] {
        let said = (&remote.key, remote.name.as_str());
        assert_eq!(said, (&app, "app"), "origin's, as git fetches from it");
    }
    let names: Vec<&str> = projects[3..].iter().map(|project| project.name.as_str()).collect();
    assert_eq!(names, ["alone", "local", "local"], "a bare repository's less its .git");
    for minted in &projects[3..] {
        assert!(matches!(minted.key, Key::Minted { .. }), "{minted:?}");
    }
    assert_ne!(projects[4].key, projects[5].key, "each its own");

    std::fs::rename(&alone, host.root.join("moved")).unwrap();
    host.restart();
    assert_eq!(host.client.projects().unwrap(), projects, "kept, a folder gone's too");
    git(&https, &["remote", "set-url", "origin", "https://github.com/owner/site.git"]);
    host.client.worktrees(&https).unwrap();
    assert_eq!(host.client.projects().unwrap(), projects, "not read as it's listed");
    host.restart();
    let site = Key::Remote {
        remote: "github.com/owner/site".into(),
    };
    let moved = &host.client.projects().unwrap()[0];
    assert_eq!((&moved.key, moved.name.as_str()), (&site, "site"), "read as it starts");

    let notices = host.client.subscribe();
    host.client.follow_projects().unwrap();
    host.client.follow(&https).unwrap();
    git(&https, &["remote", "remove", "origin"]);
    let unhosted = &told_skipping_worktrees(&notices)[0];
    assert!(matches!(unhosted.key, Key::Minted { .. }), "{unhosted:?}");
    assert_eq!(unhosted.name, "https", "read as its followed config changes");
    host.restart();
    assert_eq!(host.client.projects().unwrap()[0], *unhosted, "minted once, and kept");
}

#[test]
fn a_project_the_app_kept_whose_folder_is_gone_is_known_by_a_key_minted_for_it() {
    let host = Host::new();
    let gone = host.root.join("site.git");
    let dir = WorkspaceDir::at(host.root.join("data").join("workspace"));
    koyo_workspaced::carry_in(&dir, vec![gone.clone()], None).unwrap();

    let projects = host.client.projects().unwrap();
    assert_eq!(named(&projects), [project(&gone, "site")], "its folder's name less .git");
    assert!(matches!(projects[0].key, Key::Minted { .. }), "{projects:?}");
    host.restart();
    let notices = host.client.subscribe();
    assert_eq!(host.client.follow_projects().unwrap(), projects, "minted once, and kept");

    let back = host.repo("site.git");
    host.client.follow(&gone).unwrap();
    git(&back, &["remote", "add", "origin", "git@github.com:owner/site.git"]);
    let site = Key::Remote {
        remote: "github.com/owner/site".into(),
    };
    let told = told_skipping_worktrees(&notices);
    assert_eq!(told[0].key, site, "its remote's, once its followed config changes");
}

#[test]
fn a_projects_worktrees_are_listed_with_their_heads_and_the_users_prefix() {
    let host = Host::new();
    let app = host.repo("app");
    git(&app, &["config", "github.user", "me"]);
    host.client.add_project(&app).unwrap();
    let feature = host.root.join("feature");
    let detached = host.root.join("detached");
    git(
        &app,
        &[
            "worktree",
            "add",
            "-b",
            "me/feature",
            feature.to_str().unwrap(),
        ],
    );
    git(
        &app,
        &["worktree", "add", "--detach", detached.to_str().unwrap()],
    );
    let commit = git(&app, &["rev-parse", "HEAD"]).trim().to_owned();

    let listing = host.client.worktrees(&app).unwrap();
    let read: Vec<_> = (listing.worktrees.iter())
        .map(|worktree| (&worktree.path, &worktree.head, worktree.main))
        .collect();
    assert_eq!(
        read,
        [
            (&app, &Head::Branch("main".into()), true),
            (&detached, &Head::Detached(commit), false),
            (&feature, &Head::Branch("me/feature".into()), false),
        ]
    );
    assert_eq!(listing.user.as_deref(), Some("me"));

    let elsewhere = host.repo("elsewhere");
    let error = host.client.worktrees(&elsewhere).unwrap_err();
    assert_eq!(failure(error), Code::NotFound);
}
