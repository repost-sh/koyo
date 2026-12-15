//! The service where a checkout is in a container, against a stand-in Incus that runs each exec
//! here as it's asked for (`docs/cloud.md` 9, "Places"): the container `web`'s checkout, a linked
//! worktree of the container's own repository (3.2), is listed, its record kept there through
//! Incus, and checked before its removal, git running there as `koyo` in the folder each command
//! is about.

use std::path::{Path, PathBuf};
use std::process::Command;

use koyo_gateway_control::GatewayDir;
use koyo_incus::testing::Standin;
use koyo_place::{Layout, Place, Places};
use koyo_place::testing::ran;
use koyo_workspace_control::{
    ContainerFailure, FetchId, Head, Key, ProjectPart, Ref, Start, WorkspaceDir, WorktreeId,
};

use super::{Reach, Service};
use crate::editor::Install;
use crate::agents::Agents;
use crate::config::Own;
use crate::host::Host;
use crate::store::{Making, Stage, Store};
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
    };
    let seed = PathBuf::from(folder("seed"));
    git(&seed, &["init", "--quiet", "-b", "main"]);
    git(&seed, &["commit", "--quiet", "--allow-empty", "-m", "first"]);
    git(&root, &["clone", "--quiet", "--bare", "seed", "repository.git"]);
    let repository = root.join("repository.git");
    git(&repository, &["config", "github.user", "someone"]);
    let checkout = Path::new(&layout.work).join("web");
    git(&repository, &["worktree", "add", "--quiet", checkout.to_str().unwrap(), "main"]);
    if let Place::Container(container) =
        Places::new(standin.client(), layout.clone()).of(&checkout)
    {
        container.make_records().unwrap();
    }

    let dir = WorkspaceDir::at(root.join("workspace"));
    std::fs::create_dir(dir.root()).unwrap();
    let host = Host {
        name: "vmi3823688".to_owned(),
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
        meminfo: root.join("meminfo"),
        layout,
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
    let given: Vec<String> = ran(&standin).into_iter().filter_map(|ran| ran.given).collect();
    let written = (standin.requests().into_iter())
        .filter(|request| {
            request.method == "POST" && request.header("X-Incus-type") == Some("file")
        })
        .find(|request| request.query("path").is_none_or(|path| !given.contains(&path)))
        .unwrap();
    assert_eq!(written.query("path").as_deref(), beside.to_str());
    let owner = ["X-Incus-uid", "X-Incus-gid", "X-Incus-mode"].map(|name| written.header(name));
    assert_eq!(owner, [Some("1000"), Some("1000"), Some("0600")]);
    assert_eq!(service.list(&checkout).unwrap().worktrees[0].id, worktree.id);

    service.store.lock().add(&checkout, None).unwrap();
    let inspected = service.inspect(&checkout, &worktree.id).unwrap();
    assert_eq!(inspected.loss.head, Head::Branch("main".into()));
    assert_eq!(inspected.loss.changes, Vec::<String>::new());

    let execs = ran(&standin);
    let asked = |words: &[&str], folder: &Path| {
        (execs.iter()).any(|ran| {
            ran.program[1..=words.len()] == *words && Path::new(&ran.exec.cwd) == folder
        })
    };
    assert!(asked(&["worktree", "list"], &checkout) && asked(&["status"], &checkout));
    assert!(asked(&["rev-list", "--count"], &repository));
    let (moved, gits): (Vec<_>, Vec<_>) = execs.iter().partition(|ran| ran.program[0] == "mv");
    let mv = ["mv", "-f", "--", beside.to_str().unwrap(), record.to_str().unwrap()];
    assert_eq!(moved.iter().map(|ran| &ran.program[..]).collect::<Vec<_>>(), [mv]);
    let folders = [checkout.to_str(), repository.to_str()].map(Option::unwrap);
    for ran in gits {
        assert!(folders.contains(&ran.exec.cwd.as_str()) && ran.program[0] == "git", "{ran:?}");
    }
    for ran in execs {
        let who = (ran.exec.instance.as_str(), ran.exec.user, ran.exec.group);
        assert_eq!(who, ("web", 1000, 1000));
    }
}

#[test]
fn a_making_the_service_s_restart_cut_short_is_said_to_have_failed_at_its_step() {
    let root = Path::new(env!("KOYO_TARGET_DIR"))
        .join("ws-cut-short")
        .join(std::process::id().to_string());
    let _ = std::fs::remove_dir_all(&root);
    let dir = WorkspaceDir::at(root.join("workspace"));
    std::fs::create_dir_all(dir.root()).unwrap();
    let making = Making {
        worktree: WorktreeId("w1".into()),
        project: root.join("monorepo.git"),
        key: Key::Minted { id: "k1".into() },
        name: "monorepo-fix".into(),
        called: "fix".into(),
        start: Start::NewBranch {
            base: Ref::Local {
                branch: "main".into(),
            },
            prefix: None,
        },
        branch: "fix".into(),
        fetch: FetchId("f1".into()),
        tip: "1111".into(),
        files: false,
        identity: None,
        environment: Some("monorepo-4b825dc642cb-000000000000".into()),
        stage: Stage::Install,
        failed: None,
    };
    let failed = Making {
        worktree: WorktreeId("w2".into()),
        failed: Some(ContainerFailure::Project {
            part: ProjectPart::Install,
            detail: "install exited with 1".into(),
        }),
        ..making.clone()
    };
    let mut store = Store::load(&dir).unwrap();
    store.keep_making(making.clone()).unwrap();
    store.keep_making(failed.clone()).unwrap();
    let host = Host {
        name: "vmi3823688".to_owned(),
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
    let service = Service::new("1.0.0".into(), host, Store::load(&dir).unwrap(), reach).unwrap();
    let kept = service.store.lock().makings().to_vec();
    let _ = std::fs::remove_dir_all(&root);
    let cut = Making {
        failed: Some(ContainerFailure::Koyo {
            why: "Koyo on vmi3823688 restarted while making it.".into(),
        }),
        ..making
    };
    assert_eq!(kept, [failed, cut]);
}
