//! The service where a checkout is in a container, against a stand-in Incus that runs each exec
//! here as it's asked for (`docs/cloud.md` 9, "Places"): the container `web`'s checkout, a linked
//! worktree of the container's own repository (3.2), is listed, its record kept there through
//! Incus, and checked before its removal, git running there as `koyo` in the folder each command
//! is about.

use std::path::{Path, PathBuf};
use std::process::Command;

use koyo_gateway_control::GatewayDir;
use koyo_incus::testing::Standin;
use koyo_place::Layout;
use koyo_workspace_control::{Head, WorkspaceDir};

use super::{Reach, Service};
use crate::agents::Agents;
use crate::config::Own;
use crate::host::Host;
use crate::store::Store;
use crate::terminals::Terminals;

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

#[test]
fn a_checkout_in_a_container_is_listed_recorded_and_checked_for_removal_there() {
    let standin = Standin::here("ws-place").unwrap();
    let root = standin.socket.with_file_name("layout");
    std::fs::create_dir(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let folder = |name: &str| {
        let folder = root.join(name);
        std::fs::create_dir(&folder).unwrap();
        folder.into_os_string().into_string().unwrap()
    };
    let layout = Layout {
        work: folder("work"),
        home: folder("home"),
        records: folder("records"),
    };
    let seed = PathBuf::from(folder("seed"));
    git(&seed, &["init", "--quiet", "-b", "main"]);
    git(&seed, &["commit", "--quiet", "--allow-empty", "-m", "first"]);
    git(&root, &["clone", "--quiet", "--bare", "seed", "repository.git"]);
    let repository = root.join("repository.git");
    git(&repository, &["config", "github.user", "someone"]);
    let checkout = Path::new(&layout.work).join("web");
    git(&repository, &["worktree", "add", "--quiet", checkout.to_str().unwrap(), "main"]);

    let dir = WorkspaceDir::at(root.join("workspace"));
    std::fs::create_dir(dir.root()).unwrap();
    let host = Host {
        home: root.clone(),
        shell: PathBuf::from("/bin/sh"),
        data_dir: root.clone(),
        waits_for_login: false,
    };
    let reach = Reach {
        terminals: Terminals::new(root.join("t.sock"), "1.0.0".into()),
        agents: Agents::new(root.join("a.sock"), "1.0.0".into()),
        gateway: GatewayDir::at(root.join("gateway")),
        incus: standin.socket.clone(),
        layout,
        own: Own {
            program: root.join("koyo-workspaced"),
            words: Vec::new(),
        },
    };
    let service = Service::new("1.0.0".into(), host, Store::load(&dir).unwrap(), reach).unwrap();

    let listed = service.list(&checkout).unwrap();
    assert_eq!(listed.user.as_deref(), Some("someone"));
    let [worktree] = &listed.worktrees[..] else {
        panic!("listed {:?}", listed.worktrees);
    };
    assert_eq!((&worktree.path, &worktree.head), (&checkout, &Head::Branch("main".into())));
    let record = repository.join("worktrees/web/koyo-worktree.json");
    let kept: serde_json::Value = serde_json::from_slice(&std::fs::read(&record).unwrap()).unwrap();
    assert_eq!(kept["id"].as_str(), Some(worktree.id.0.as_str()));
    let beside = record.with_file_name("koyo-worktree.json.new");
    let written = (standin.requests().into_iter())
        .find(|request| request.method == "POST" && request.path().ends_with("/files"))
        .unwrap();
    assert_eq!(written.query("path").as_deref(), beside.to_str());
    let owner = ["X-Incus-uid", "X-Incus-gid", "X-Incus-mode"].map(|name| written.header(name));
    assert_eq!(owner, [Some("1000"), Some("1000"), Some("0600")]);
    assert_eq!(service.list(&checkout).unwrap().worktrees[0].id, worktree.id);

    service.store.lock().add(&checkout, None).unwrap();
    let inspected = service.inspect(&checkout, &worktree.id).unwrap();
    assert_eq!(inspected.loss.head, Head::Branch("main".into()));
    assert_eq!(inspected.loss.changes, Vec::<String>::new());

    let execs = standin.execs();
    let ran = |words: &[&str], folder: &Path| {
        (execs.iter()).any(|exec| {
            exec.argv[1..=words.len()] == *words && Path::new(&exec.cwd) == folder
        })
    };
    assert!(ran(&["worktree", "list"], &checkout) && ran(&["status"], &checkout));
    assert!(ran(&["rev-list", "--count"], &repository));
    let (moved, gits): (Vec<_>, Vec<_>) = execs.iter().partition(|exec| exec.argv[0] == "mv");
    let mv = ["mv", "-f", "--", beside.to_str().unwrap(), record.to_str().unwrap()];
    assert_eq!(moved.iter().map(|exec| &exec.argv[..]).collect::<Vec<_>>(), [mv]);
    let folders = [checkout.to_str(), repository.to_str()].map(Option::unwrap);
    for exec in gits {
        assert!(folders.contains(&exec.cwd.as_str()) && exec.argv[0] == "git", "{exec:?}");
    }
    for exec in execs {
        assert_eq!((exec.instance.as_str(), exec.user, exec.group), ("web", 1000, 1000));
    }
}
