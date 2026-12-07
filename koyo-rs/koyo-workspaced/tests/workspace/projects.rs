use std::path::Path;

use crossbeam_channel::Receiver;
use koyo_workspace_control::{Code, Head, Notice, Project, Worktree};

use crate::{Host, WAIT, failure, git};

fn project(path: &Path, name: &str) -> Project {
    Project {
        path: path.to_owned(),
        name: name.into(),
    }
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
    assert_eq!(added.project, project(&alpha, "alpha"));
    assert_eq!(added.worktrees.len(), 2);
    assert_eq!(added.user, None);
    host.client.add_project(&beta).unwrap();
    host.client.add_project(&alpha).unwrap();
    let both = vec![project(&alpha, "alpha"), project(&beta, "beta")];
    assert_eq!(host.client.projects().unwrap(), both);

    host.restart();
    assert_eq!(host.client.projects().unwrap(), both);
    host.client.remove_project(&alpha).unwrap();
    host.client.remove_project(&alpha).unwrap();
    host.restart();
    assert_eq!(
        host.client.projects().unwrap(),
        vec![project(&beta, "beta")]
    );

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

#[test]
fn a_connection_following_the_projects_hears_each_one_another_adds_or_removes() {
    let host = Host::new();
    let alpha = host.repo("alpha");
    let beta = host.repo("beta");
    host.client.add_project(&alpha).unwrap();
    let other = host.client();
    let notices = other.subscribe();
    assert_eq!(
        other.follow_projects().unwrap(),
        vec![project(&alpha, "alpha")]
    );

    host.client.add_project(&alpha).unwrap();
    host.client.add_project(&beta).unwrap();
    let both = vec![project(&alpha, "alpha"), project(&beta, "beta")];
    assert_eq!(told(&notices), both, "an add changing nothing tells nothing");
    host.client.remove_project(&alpha).unwrap();
    host.client.remove_project(&alpha).unwrap();
    host.client.remove_project(&beta).unwrap();
    assert_eq!(told(&notices), vec![project(&beta, "beta")]);
    assert_eq!(told(&notices), Vec::new(), "nor a removal changing nothing");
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
    assert_eq!(
        listing.worktrees,
        vec![
            Worktree {
                path: app,
                head: Head::Branch("main".into()),
                main: true,
            },
            Worktree {
                path: detached,
                head: Head::Detached(commit),
                main: false,
            },
            Worktree {
                path: feature,
                head: Head::Branch("me/feature".into()),
                main: false,
            },
        ]
    );
    assert_eq!(listing.user.as_deref(), Some("me"));

    let elsewhere = host.repo("elsewhere");
    let error = host.client.worktrees(&elsewhere).unwrap_err();
    assert_eq!(failure(error), Code::NotFound);
}
