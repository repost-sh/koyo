//! A project's worktrees followed while the platform takes its time to start watching: a change the
//! service made is sent all the same, another project's follow isn't held up, and what was written
//! before it watches is sent once it does.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use koyo_gateway_control::GatewayDir;
use koyo_place::Layout;
use koyo_workspace_control::{Listing, WorkspaceDir};
use notify::{Config, EventHandler, RecursiveMode, Watcher, WatcherKind};
use tokio::sync::mpsc;

use super::*;
use crate::agents::Agents;
use crate::config::Own;
use crate::editor::Install;
use crate::host::Host;
use crate::service::Reach;
use crate::terminals::Terminals;

/// How long a test waits for what it waits on.
const PATIENCE: Duration = Duration::from_secs(20);

/// A watcher that starts watching each time it's let, and reports nothing.
struct Slow(Receiver<()>);

impl Watcher for Slow {
    fn new<F: EventHandler>(_: F, _: Config) -> notify::Result<Slow> {
        Err(notify::Error::generic("a test makes it"))
    }

    fn watch(&mut self, _: &Path, _: RecursiveMode) -> notify::Result<()> {
        let _ = self.0.recv();
        Ok(())
    }

    fn unwatch(&mut self, _: &Path) -> notify::Result<()> {
        let _ = self.0.recv();
        Ok(())
    }

    fn kind() -> WatcherKind {
        WatcherKind::NullWatcher
    }
}

/// Runs git in `dir` for the test's own setup, as the test's user.
fn git(dir: &Path, args: &[&str]) {
    let ran = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(ran.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ran.stderr));
}

/// A host in a folder of `test`'s own, with the repositories `projects` as its projects.
fn host<const N: usize>(test: &str, projects: [&str; N]) -> (Arc<Service>, [PathBuf; N]) {
    let root = Path::new(env!("KOYO_TARGET_DIR"))
        .join(format!("test-workspace-{test}"))
        .join(std::process::id().to_string());
    drop(std::fs::remove_dir_all(&root));
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let repositories = projects.map(|name| {
        let repository = root.join(name);
        std::fs::create_dir(&repository).unwrap();
        git(&repository, &["init", "--quiet", "-b", "main"]);
        git(&repository, &["commit", "--quiet", "--allow-empty", "-m", "first"]);
        repository
    });
    let dir = WorkspaceDir::at(root.join("workspace"));
    std::fs::create_dir(dir.root()).unwrap();
    let mut store = Store::load(&dir).unwrap();
    for repository in &repositories {
        store.add(repository, None).unwrap();
    }
    let host = Host {
        name: "mac".to_owned(),
        home: root.clone(),
        shell: PathBuf::from("/bin/sh"),
        data_dir: root.clone(),
        waits_for_login: false,
    };
    let reach = Reach {
        terminals: Terminals::new(root.join("t.sock"), "1.0.0".into()),
        agents: Agents::new(root.join("a.sock"), "1.0.0".into()),
        gateway: GatewayDir::at(root.join("gateway")),
        incus: root.join("incus.sock"),
        meminfo: root.join("meminfo"),
        layout: Layout::server(),
        own: Own {
            program: root.join("koyo-workspaced"),
            words: Vec::new(),
        },
        editor: Install {
            tree: None,
            idle: crate::editor::IDLE_STOP,
            listens: crate::editor::LISTENS_WITHIN,
        },
    };
    (Service::new("1.0.0".into(), host, store, reach).unwrap(), repositories)
}

/// Follows `project` with a watcher that starts each time the sender given back says so.
fn followed_slowly(service: &Arc<Service>, project: &Path) -> (mpsc::Receiver<Listing>, Sender<()>) {
    let (starts, started) = crossbeam_channel::unbounded();
    let (follower, sent) = service.follows.follower();
    let first = (service.follows)
        .follow_with(service, project, follower, |_| Ok(Slow(started)))
        .unwrap();
    assert_eq!(first.worktrees.len(), 1);
    (sent, starts)
}

/// Waits for a list of `count` worktrees among those `sent`.
fn listed(sent: &mut mpsc::Receiver<Listing>, count: usize) {
    let until = Instant::now() + PATIENCE;
    while Instant::now() < until {
        match sent.try_recv() {
            Ok(listing) if listing.worktrees.len() == count => return,
            Ok(_) => {}
            Err(_) => std::thread::park_timeout(Duration::from_millis(5)),
        }
    }
    panic!("no list of {count} worktrees was sent");
}

#[test]
fn a_change_the_service_made_is_sent_while_the_watch_starts_and_no_other_follow_waits() {
    let (service, [app, site]) = host("follow-slow", ["app", "site"]);
    let (mut sent, _starts) = followed_slowly(&service, &app);

    git(&app, &["worktree", "add", "--quiet", "-b", "side", "../side"]);
    service.follows.changed(&app);
    listed(&mut sent, 2);
    git(&app, &["worktree", "remove", "../side"]);
    service.follows.changed(&app);
    listed(&mut sent, 1);

    let (follower, _other) = service.follows.follower();
    let other = service.follows.follow(&service, &site, follower).unwrap();
    assert_eq!(other.worktrees.len(), 1);
}

#[test]
fn what_was_written_before_the_watch_started_is_sent_once_it_does() {
    let (service, [app]) = host("follow-late", ["app"]);
    let (mut sent, starts) = followed_slowly(&service, &app);

    git(&app, &["worktree", "add", "--quiet", "-b", "side", "../side"]);
    assert!(sent.try_recv().is_err());
    starts.send(()).unwrap();
    listed(&mut sent, 2);
}
