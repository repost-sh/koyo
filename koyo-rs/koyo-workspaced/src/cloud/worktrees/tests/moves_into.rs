//! A worktree moved from this Mac into Cloud (`docs/cloud.md` 3.6, claim 9, `docs/hosts.md` 4.3):
//! the server's part of the move, asked as this Mac's service asks it, the move's commits served
//! from this Mac's repository by the stub's pipe. The work arrives in a container of its own,
//! copied from the environment of its uncommitted `.koyo/`, with its ticked `.env` alone, its
//! status as it left, and turns over to a keeper that installs, then starts it; an environment
//! that fails undoes the move; and a server not ready, work with no environment, and a branch
//! another of its worktrees has, current or parked, stop it before anything changes.

use crossbeam_channel::{Receiver, RecvTimeoutError};
use koyo_git::{Place, Repo, Snapshot};
use koyo_incus::StateChange;
use koyo_workspace_control::{Checked, Coming, MoveId, Reason, Reception, Sent, Settled, WorktreeId};

use super::*;
use crate::record::{Record, State};

/// The container the move arrives in.
const NAME: &str = "monorepo-fix-login";

/// This Mac's worktree on `fix-login`: a commit of its own, then a staged file, a changed one,
/// an untracked one, `.koyo/` changed and not committed, and its own ignored `.env`. Its folder,
/// and its work snapshotted for the move `id`, with the `.env` ticked.
fn source(server: &Server, id: &MoveId) -> (PathBuf, Snapshot) {
    let worktree = server.root.join("mac-worktrees").join("fix-login");
    let folder = worktree.to_str().unwrap();
    git(&server.mac, &["worktree", "add", "--quiet", "-b", "fix-login", folder]);
    fs::write(worktree.join("README.md"), "readme\n").unwrap();
    git(&worktree, &["add", "README.md"]);
    git(&worktree, &["commit", "--quiet", "-m", "readme"]);
    fs::write(worktree.join("staged.txt"), "staged\n").unwrap();
    git(&worktree, &["add", "staged.txt"]);
    fs::write(worktree.join("README.md"), "changed\n").unwrap();
    fs::write(worktree.join("untracked.txt"), "untracked\n").unwrap();
    fs::write(worktree.join(".koyo/flake.nix"), "{ outputs = _: { moved = true; }; }\n").unwrap();
    fs::write(worktree.join(".env"), format!("{SECRET}\n")).unwrap();
    let mac = Repo::open(&Place::Here, &server.mac).unwrap();
    let sent = mac.snapshot(&worktree, &id.0, &[".env".to_owned()]).unwrap();
    (worktree, sent)
}

/// What this Mac's service says comes, of the worktree `worktree` whose work left as `sent`.
fn coming(id: &MoveId, worktree: &WorktreeId, sent: &Snapshot) -> Coming {
    Coming {
        id: id.clone(),
        key: key(),
        name: "monorepo".to_owned(),
        origin: None,
        worktree: worktree.clone(),
        called: "fix-login".to_owned(),
        branch: "fix-login".to_owned(),
        sent: Sent {
            tip: sent.tip.clone(),
            staged: sent.staged.clone(),
            work: sent.work.clone(),
        },
        carried: true,
        moves: 0,
        parked: Vec::new(),
        environment: true,
        identity: Some(Identity {
            name: "Ada".to_owned(),
            email: "ada@example.com".to_owned(),
        }),
    }
}

/// The states of a follow of how a move is received, `states`, read until one no longer says
/// it's receiving: that one, each said to `heard` as it comes.
fn received(states: &Receiver<Reception>, heard: impl Fn(&Reception)) -> Reception {
    let mut states = states.iter().inspect(|state| heard(state));
    let ended = states.find(|state| !matches!(state, Reception::Receiving { .. }));
    ended.expect("the follow ended before receiving did")
}

/// `git status` in `dir`, every untracked file listed.
fn status(dir: &Path) -> String {
    git(dir, &["--no-optional-locks", "status", "--porcelain=v1", "-uall"])
}

/// The refs under `refs/koyo/moves` of the repository at `repository`.
fn move_refs(repository: &Path) -> String {
    git(repository, &["for-each-ref", "--format=%(refname)", "refs/koyo/moves"])
}

#[test]
fn a_worktree_moves_into_its_own_container_with_its_status_and_its_ticked_files_alone() {
    let server = Server::new("cloud-move-into");
    let (id, worktree) = (MoveId("m1".into()), WorktreeId("w1".into()));
    let (folder, sent) = source(&server, &id);
    let tree = git(&server.mac, &["rev-parse", &format!("{}:.koyo", sent.work)]);
    let environment = snapshot::name("monorepo", tree.trim());
    let committed = git(&server.mac, &["rev-parse", &format!("{}:.koyo", sent.tip)]);
    assert_ne!(environment, snapshot::name("monorepo", committed.trim()));
    server.gate(&environment, "install");
    for step in ["install", "start"] {
        server.gate(NAME, step);
    }

    let checked = server.client.check_move(&key(), &worktree, "fix-login", true).unwrap();
    assert_eq!(checked, Checked::First { tip: None });
    let receiving = server.client.receive_move(coming(&id, &worktree, &sent)).unwrap();
    assert_eq!(receiving, Reception::Receiving { environment: false });
    let (states, _following) = server.client.follow_reception(&id).unwrap();
    let making = states.iter().find(|state| *state != receiving);
    assert_eq!(making, Some(Reception::Receiving { environment: true }));
    server.release(&environment, "install");
    let arrived = received(&states, |_| {});
    let ended = states.recv_timeout(WAIT);
    assert_eq!(ended, Err(RecvTimeoutError::Disconnected), "the follow went on once it arrived");
    let checkout = server.checkout(NAME);
    let system = koyo_gateway_control::System::Linux;
    assert_eq!(arrived, Reception::Arrived { folder: checkout.clone(), system });
    let project = server.dir.repositories().join("monorepo.git");
    assert!(server.client.worktrees(&project).unwrap().worktrees.is_empty());

    server.client.turn_over(&id).unwrap();
    let listed = server.client.worktrees(&project).unwrap().worktrees;
    let moved = listed.into_iter().find(|listed| listed.id == worktree).unwrap();
    assert_eq!((moved.path.as_path(), moved.moves), (checkout.as_path(), 1));
    server.until(&project, &moved, working(ContainerStep::Install));
    server.release(NAME, "install");
    server.until(&project, &moved, working(ContainerStep::Start));
    server.release(NAME, "start");
    server.until(&project, &moved, running);
    let settled = server.client.settle_move(&id, &worktree, 0).unwrap();
    assert_eq!(settled, Settled { whole: true });

    assert_eq!(status(&checkout), status(&folder));
    assert_eq!(git(&checkout, &["branch", "--show-current"]).trim(), "fix-login");
    assert_eq!(fs::read_to_string(checkout.join(".env")).unwrap(), format!("{SECRET}\n"));
    assert!(!checkout.join(".env.production").exists());
    let secret = git(&folder, &["hash-object", ".env"]);
    let objects = git(&project, &["cat-file", "--batch-all-objects", "--batch-check"]);
    assert!(!objects.contains(secret.trim()), "the server's repository has the ticked file");
    assert_eq!(fs::read_to_string(checkout.join("installed")).unwrap(), "1\n");
    assert_eq!(fs::read_to_string(checkout.join("started")).unwrap(), "services\nstarted\n");
    let own = server.root.join("workspace/makings");
    assert_eq!(fs::read_dir(own).map_or(0, Iterator::count), 0);
    let repository = PathBuf::from(server.layout.repository());
    for repository in [&project, &repository] {
        assert_eq!(move_refs(repository), "");
    }
    let config = format!("{}/config", repository.display());
    let email = git(&server.root, &["config", "--file", &config, "user.email"]);
    assert_eq!(email.trim(), "ada@example.com");

    let container = &server.model.instances(WORKTREES)[NAME];
    let source = json!({"type": "copy", "source": format!("{environment}/ready"),
        "project": ENVIRONMENTS});
    assert_eq!(container.source, source);
    assert_eq!(container.config["boot.autostart"], "true");
    assert_eq!(container.config["user.koyo.worktree"], "w1");
    assert_eq!(container.config["user.koyo.called"], "fix-login");
    assert_ne!(container.config.get("user.koyo.install").map(String::as_str), Some("due"));
    assert!(server.model.instances(ENVIRONMENTS).contains_key(&environment));
    assert_eq!(tip(&repository, "refs/koyo/environment"), Some(sent.tip));
    let requests = server.standin.requests();
    let at = |found: &dyn Fn(&koyo_incus::testing::Request) -> bool| {
        requests.iter().position(found).unwrap()
    };
    let pruned = at(&|request| {
        koyo_incus::testing::Exec::of(request).is_some_and(|exec| {
            exec.instance == environment && exec.argv.iter().any(|word| word == "--prune=now")
        })
    });
    let snapshotted = at(&|request| {
        let snapshots = format!("/1.0/instances/{environment}/snapshots");
        request.method == "POST" && request.path() == snapshots
    });
    assert!(pruned < snapshotted, "the environment kept the work until its snapshot");
    server.standin.assert_nothing_on_a_command_line(&[SECRET, PRODUCTION]);
}

#[test]
fn work_whose_environment_the_server_has_arrives_never_saying_it_s_made() {
    let server = Server::new("cloud-move-found");
    let (project, made) = server.create_from_mac("docs", from_main(), &[]).unwrap();
    server.until(&project, &made, running);
    let (id, worktree) = (MoveId("m1".into()), WorktreeId("w1".into()));
    let folder = server.root.join("mac-worktrees").join("fix-login");
    git(&server.mac, &["worktree", "add", "--quiet", "-b", "fix-login", folder.to_str().unwrap()]);
    fs::write(folder.join(".env"), format!("{SECRET}\n")).unwrap();
    let mac = Repo::open(&Place::Here, &server.mac).unwrap();
    let sent = mac.snapshot(&folder, &id.0, &[".env".to_owned()]).unwrap();

    let receiving = server.client.receive_move(coming(&id, &worktree, &sent)).unwrap();
    assert_eq!(receiving, Reception::Receiving { environment: false });
    let heard = Mutex::new(Vec::new());
    let (states, _following) = server.client.follow_reception(&id).unwrap();
    let arrived = received(&states, |state| heard.lock().push(state.clone()));
    let system = koyo_gateway_control::System::Linux;
    assert_eq!(arrived, Reception::Arrived { folder: server.checkout(NAME), system });
    let making = Reception::Receiving { environment: true };
    assert!(!heard.lock().contains(&making), "{:?}", heard.lock());
}

#[test]
fn an_environment_that_fails_undoes_the_move_and_leaves_nothing_of_it() {
    let server = Server::new("cloud-move-fails");
    let (id, worktree) = (MoveId("m1".into()), WorktreeId("w1".into()));
    let (_, sent) = source(&server, &id);
    let tree = git(&server.mac, &["rev-parse", &format!("{}:.koyo", sent.work)]);
    let environment = snapshot::name("monorepo", tree.trim());
    fs::write(server.root.join(format!("fail-install-{environment}")), "").unwrap();
    server.gate(&environment, "install");

    let receiving = server.client.receive_move(coming(&id, &worktree, &sent)).unwrap();
    let (states, _following) = server.client.follow_reception(&id).unwrap();
    let making = states.iter().find(|state| *state != receiving);
    assert_eq!(making, Some(Reception::Receiving { environment: true }));
    server.release(&environment, "install");
    let ended = received(&states, |_| {});
    let detail = "install exited with 1".to_owned();
    assert_eq!(ended, Reception::Failed { detail });
    let settled = server.client.settle_move(&id, &worktree, 0).unwrap();
    assert_eq!(settled, Settled { whole: false });

    assert!(server.model.instances(WORKTREES).is_empty());
    assert!(!server.model.instances(ENVIRONMENTS).contains_key(&environment));
    let project = server.dir.repositories().join("monorepo.git");
    assert!(!project.exists(), "the repository made for the move is still there");
    assert_eq!(server.client.projects().unwrap(), Vec::new());
    let own = server.root.join("workspace/makings");
    assert_eq!(fs::read_dir(own).map_or(0, Iterator::count), 0);
    let (states, _following) = server.client.follow_reception(&id).unwrap();
    let unknown = Reception::Failed {
        detail: "It isn't arriving there.".to_owned(),
    };
    assert_eq!(states.iter().collect::<Vec<_>>(), vec![unknown]);
}

#[test]
fn a_server_not_ready_work_without_an_environment_and_a_branch_another_worktree_has_stop_it() {
    let server = Server::new("cloud-move-refused");
    let worktree = WorktreeId("w1".into());
    let check = |branch: &str, environment: bool| {
        let checked = server.client.check_move(&key(), &worktree, branch, environment).unwrap();
        match checked {
            Checked::Refused { reason } => Some(reason),
            Checked::First { .. } | Checked::Parked { .. } => None,
        }
    };
    assert_eq!(check("fix-login", false), Some(Reason::NoEnvironment));
    let ready = server.service.cloud();
    let readiness = Readiness::Preparing {
        done: Vec::new(),
        step: None,
    };
    let preparing = Cloud { readiness: readiness.clone(), ..ready.clone() };
    server.service.say_cloud(&preparing, false);
    assert_eq!(check("fix-login", true), Some(Reason::NotReady { readiness }));
    server.service.say_cloud(&ready, false);

    let (project, current) = server.create_from_mac("fix-login", from_main(), &[]).unwrap();
    server.until(&project, &current, running);
    let main = git(&server.mac, &["rev-parse", "main"]);
    git(&project, &["update-ref", "refs/heads/main", main.trim()]);
    let parked = server.client.create_worktree(&project, "docs", from_main()).unwrap();
    server.until(&project, &parked, running);
    let docs = server.checkout("monorepo-docs");
    server.service.cloud.keepers.stand_aside("monorepo-docs");
    let place = server.service.places.of(&docs);
    let git_dir = koyo_git::git_dir(&place, &docs).unwrap();
    let record = Record {
        id: parked.id,
        state: State::Parked { branch: "docs".into() },
        moves: 1,
        parked: Vec::new(),
    };
    server.service.records.bring(&place, &git_dir, &record).unwrap();
    server.standin.client().change_state("monorepo-docs", StateChange::ForceStop).unwrap();
    let listed = server.client.worktrees(&project).unwrap().worktrees;
    assert_eq!(listed.iter().map(|listed| &listed.id).collect::<Vec<_>>(), [&current.id]);

    assert_eq!(check("fix-login", true), Some(Reason::BranchOpen));
    assert_eq!(check("docs", true), Some(Reason::BranchOpen));
    assert_eq!(check("other", true), None);
    let mine = server.client.check_move(&key(), &current.id, "fix-login", true).unwrap();
    assert!(matches!(mine, Checked::First { .. }), "{mine:?}");
}
