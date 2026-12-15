//! A worktree moved out of its container on one server to another and back (`docs/cloud.md` 3.2,
//! 3.6, claims 9 and 10, `docs/hosts.md` 4.3, 4.5), each server's service with its own Incus and
//! layout, the two in one pool (`gateway`), the move's commits served from the container the
//! work leaves, and the container it arrives in named after what the worktree is called, as on
//! the first server, made unique only when that name is taken there. The container it leaves is
//! parked: stopped, the server's boot not starting it, with no
//! keeper and listed by no client, its chats forgotten, and stopped still after the server
//! restarts. The work comes back to it with its dependencies still there, its keeper running
//! `start` and not `install`. A parked copy that changed stops the move back, changing nothing,
//! until its changes are discarded; and a parked container is removed with its branch kept in the
//! server's repository.
//!
//! The project's `.koyo/` names the gates of the first server's folder, so each step a test
//! watches on either server waits at a gate there.

use koyo_gateway_control::DeviceId;
use koyo_workspace_control::{MoveState, Moving, Reason, WorktreeId};

use super::*;
use crate::record::State;

/// The worktree's container, named after what it's called, `fix-login`.
const NAME: &str = "monorepo-fix-login";
/// Its container on a server where another worktree called that has the name.
const TAKEN: &str = "monorepo-fix-login-2";

/// Moves the worktree `worktree` of `project` from `from` to the host `to`, and waits until the
/// move ends: what stopped it, none when it was made.
fn moved(from: &Server, to: DeviceId, project: &Path, worktree: &WorktreeId) -> Option<Reason> {
    let (listings, _following) = from.client.follow_worktrees(project).unwrap();
    from.client.start_move(project, worktree, to, Vec::new()).unwrap();
    let deadline = Instant::now() + WAIT;
    loop {
        match from.service.moves.moving(worktree) {
            None => return None,
            Some(Moving {
                state: MoveState::Failed { reason },
                ..
            }) => return Some(reason),
            Some(_) => {}
        }
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "the move of {worktree} never ended");
        drop(listings.recv_timeout(left));
    }
}

/// The worktree `worktree` of `project` on `server` once the keeper of its container `name` ran
/// `start`, which waits at its gate in the folder of `gates` until then.
fn started(
    server: &Server,
    gates: &Server,
    project: &Path,
    (worktree, name): (&Worktree, &str),
) -> Worktree {
    server.until(project, worktree, working(ContainerStep::Start));
    gates.release(name, "start");
    server.until(project, worktree, running)
}

/// Whether the container `name` on `server` is stopped, the server's boot not starting it.
fn parked(server: &Server, name: &str) -> bool {
    let container = &server.model.instances(WORKTREES)[name];
    container.status == "Stopped" && container.config["boot.autostart"] == "false"
}

/// Whether `server` lists the worktree `worktree` of `project`.
fn listed(server: &Server, project: &Path, worktree: &WorktreeId) -> bool {
    let listed = server.client.worktrees(project).unwrap().worktrees;
    listed.iter().any(|listed| listed.id == *worktree)
}

/// How many times `install` ran in the container `name` on `server`, as its Incus was asked.
fn installs(server: &Server, name: &str) -> usize {
    (server.standin.requests().iter())
        .filter_map(koyo_incus::testing::Exec::of)
        .filter(|exec| exec.instance == name)
        .filter(|exec| exec.argv.iter().any(|word| word.contains("> installed")))
        .count()
}

/// `git status` in `dir`, every untracked file listed.
fn status(dir: &Path) -> String {
    git(dir, &["--no-optional-locks", "status", "--porcelain=v1", "-uall"])
}

/// Two servers in one pool, the worktree on `fix-login` made on the first and running, a commit
/// of its own on its branch: the servers, their devices, the project on the first and the
/// worktree.
fn worktree_on_a() -> ((Server, Server), [DeviceId; 2], PathBuf, Worktree) {
    let (a, b) = (Server::new("cloud-round-a"), Server::new("cloud-round-b"));
    let devices = gateway::join([&a, &b]);
    let (project, made) = a.create_from_mac("fix-login", from_main(), &[]).unwrap();
    a.until(&project, &made, running);
    git(&a.checkout(NAME), &["commit", "--quiet", "--allow-empty", "-m", "on a"]);
    ((a, b), devices, project, made)
}

#[test]
fn a_worktree_leaves_its_container_parked_and_comes_back_to_it_without_installing_again() {
    let ((a, b), [on_a, on_b], project, made) = worktree_on_a();
    let checkout = a.checkout(NAME);
    fs::write(checkout.join("notes.txt"), "notes\n").unwrap();
    a.gate(NAME, "start");

    assert_eq!(moved(&a, on_b, &project, &made.id), None);
    let there = b.dir.repositories().join("monorepo.git");
    let arrived = started(&b, &a, &there, (&made, NAME));
    assert_eq!((arrived.path.as_path(), arrived.moves), (b.checkout(NAME).as_path(), 1));
    assert_eq!(status(&b.checkout(NAME)), status(&checkout));
    assert_eq!(status(&checkout), "?? notes.txt\n");
    assert!(parked(&a, NAME));
    assert!(a.service.cloud.keepers.of(&project, &made.id).is_none());
    assert!(!listed(&a, &project, &made.id));
    let record = a.service.container_record(&made.id).unwrap().unwrap();
    assert_eq!(record.state, State::Parked { branch: "fix-login".into() });
    assert!(forgotten(&a.agents).contains(&checkout.display().to_string()));
    a.model.reboot();
    assert!(parked(&a, NAME));

    fs::write(b.checkout(NAME).join("back.txt"), "back\n").unwrap();
    assert_eq!(moved(&b, on_a, &there, &made.id), None);
    let back = started(&a, &a, &project, (&made, NAME));
    assert_eq!((back.path.as_path(), back.moves), (checkout.as_path(), 2));
    assert_eq!(status(&checkout), "?? back.txt\n?? notes.txt\n");
    assert_eq!(fs::read_to_string(checkout.join("installed")).unwrap(), "1\n");
    assert_eq!(installs(&a, NAME), 1);
    let twice = "services\nstarted\nservices\nstarted\n";
    assert_eq!(fs::read_to_string(checkout.join("started")).unwrap(), twice);
    assert_eq!(a.model.instances(WORKTREES)[NAME].config["boot.autostart"], "true");
    assert!(parked(&b, NAME));
    assert!(!listed(&b, &there, &made.id));
}

#[test]
fn a_parked_copy_that_changed_is_refused_then_discarded_and_brought_forward() {
    let ((a, b), [on_a, on_b], project, made) = worktree_on_a();
    let work = tip(&a.checkout(NAME), "HEAD").unwrap();
    let main = Start::Existing {
        branch: Ref::Local {
            branch: "main".into(),
        },
    };
    let (there, other) = b.create_from_mac("fix-login", main, &[]).unwrap();
    b.until(&there, &other, running);
    a.gate(TAKEN, "start");
    assert_eq!(moved(&a, on_b, &project, &made.id), None);
    let arrived = started(&b, &a, &there, (&made, TAKEN));
    assert_eq!(arrived.path, b.checkout(TAKEN));
    let stray = a.checkout(NAME).join("stray.txt");
    fs::write(&stray, "changed while parked\n").unwrap();

    assert_eq!(moved(&b, on_a, &there, &made.id), Some(Reason::ParkedChanged));
    assert!(stray.exists());
    assert!(parked(&a, NAME));
    assert!(listed(&b, &there, &made.id));
    a.client.discard_parked_changes(&key(), &made.id).unwrap();
    assert!(!stray.exists());
    assert!(parked(&a, NAME));
    a.gate(NAME, "start");
    assert_eq!(moved(&b, on_a, &there, &made.id), None);
    let back = started(&a, &a, &project, (&made, NAME));
    assert_eq!(back.moves, 2);
    assert_eq!(status(&a.checkout(NAME)), "");

    assert!(parked(&b, TAKEN));
    b.client.remove_parked(&key(), &made.id, false).unwrap();
    let left = b.model.instances(WORKTREES);
    assert!(!left.contains_key(TAKEN) && left.contains_key(NAME));
    let kept = format!("refs/koyo/worktrees/{}/fix-login", made.id);
    for kept in ["refs/heads/fix-login", &kept] {
        assert_eq!(tip(&there, kept).as_ref(), Some(&work), "{kept}");
    }
}
