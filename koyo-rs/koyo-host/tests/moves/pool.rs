//! A project's worktrees across the pool's hosts besides a move (`docs/hosts.md` 6.4, 6.5;
//! claims 2 and 11): New Worktree on a Mac host other than the one its base is read on brings the
//! base from there, over the pipe a move's commits come through, into its repository of the
//! project or one made for it (on a server, Linux, a new worktree is a container of its own,
//! which `koyo-workspaced`'s tests make against a stand-in Incus); a worktree's record lists the hosts that hold a parked copy, as
//! each move brings it; and a removed worktree's parked copies go, at once from a host that's up,
//! from one that was offline when it's back, and from one whose service failed when it's told
//! again. A worktree waiting to move or moving isn't removed.

use std::path::Path;
use std::time::{Duration, Instant};

use koyo_agent::protocol::model::Status;
use koyo_gateway_control::DeviceId;
use koyo_workspace_control::{ClientError, Code, Copies, Failure, MoveState, WorktreeId};

use crate::fix::Fix;
use crate::{
    Host, WAIT, go, held_filter, joined, moved, origin, pair, settled, until, until_kept,
    when_read, worktree_in,
};


/// Waits until `holds`, looking again every little while.
fn until_true(what: &str, holds: impl Fn() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !holds() {
        assert!(Instant::now() < deadline, "{what} never came");
        std::thread::park_timeout(Duration::from_millis(50));
    }
}

/// The removals `host`'s service still owes the pool's other hosts, as `removals.json` says.
fn owed(host: &Host) -> Vec<serde_json::Value> {
    let file = host.root.join("d/workspace/removals.json");
    let text = std::fs::read_to_string(file).unwrap_or_else(|_| "{}".to_owned());
    let kept: serde_json::Value = serde_json::from_str(&text).unwrap();
    kept["removals"].as_array().cloned().unwrap_or_default()
}

/// Whether `host`'s gateway is connected to `other`'s.
fn connected(host: &Host, other: DeviceId) -> bool {
    let mut gateway = koyo_gateway_control::Client::connect(&host.gateway_dir()).unwrap();
    (gateway.pool().unwrap().iter()).any(|member| member.device == other && member.connected)
}

/// Removes the worktree `id` of `project` on `host`, with its branch, as the window does once
/// the person was shown what goes.
fn remove(host: &Host, project: &Path, id: &WorktreeId) {
    let loss = host.client.inspect_worktree(project, id).unwrap().loss;
    host.client
        .remove_worktree(project, id, loss, true)
        .unwrap();
}

/// Three hosts, `a`, `b` and `c`, in one pool: `b` and `c` join `a`'s.
fn trio() -> (Host, Host, Host) {
    let (a, b) = pair();
    let (a, c) = joined(a, Host::start("c"));
    (a, b, c)
}

/// The hosts that hold a parked copy of the worktree checked out at `checkout` on `host`, as
/// its record says.
fn parked_by_record(host: &Host, checkout: &Path) -> Vec<DeviceId> {
    let git_dir = host.git(checkout, &["rev-parse", "--absolute-git-dir"]);
    let file = Path::new(git_dir.trim()).join("koyo-worktree.json");
    let record: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    serde_json::from_value(record["parked"].clone()).unwrap()
}

/// `hosts`, in order.
fn sorted(mut hosts: Vec<DeviceId>) -> Vec<DeviceId> {
    hosts.sort();
    hosts
}

/// Why `host` refuses to remove the worktree `id` of `project`.
fn removal_refused(host: &Host, project: &Path, id: &WorktreeId) -> Failure {
    let loss = host.client.inspect_worktree(project, id).unwrap().loss;
    match host.client.remove_worktree(project, id, loss, true) {
        Err(ClientError::Failed(failure)) => failure,
        other => panic!("it wasn't refused: {other:?}"),
    }
}

#[test]
fn removing_a_worktree_removes_its_parked_copy_on_a_host_that_is_up() {
    let (a, b) = pair();
    let seed = origin(&a);
    let (app_a, app_b) = (a.clone_of(&seed), b.clone_of(&seed));
    let fix = a.worktree(&app_a, "fix");
    moved((&a, &app_a), (&b, &app_b), &fix);
    until_kept(&a, |_| settled(&a));
    let copies = b.client.worktree_copies(&app_b, &fix.id).unwrap();
    let on_a = Copies {
        parked: vec![a.device()],
        owed: Vec::new(),
    };
    assert_eq!(copies, on_a);

    remove(&b, &app_b, &fix.id);
    until_true("b's removal told", || owed(&b).is_empty());
    assert!(!fix.path.exists(), "a's parked copy is gone");
    assert_eq!(a.koyo_refs(&app_a), "");
    assert_eq!(a.git(&app_a, &["branch", "--list", "fix"]), "");
}

#[test]
fn removing_a_worktree_removes_the_parked_copy_of_a_host_offline_then_once_it_is_back() {
    let (a, b) = pair();
    let seed = origin(&a);
    let (app_a, app_b) = (a.clone_of(&seed), b.clone_of(&seed));
    let fix = a.worktree(&app_a, "fix");
    moved((&a, &app_a), (&b, &app_b), &fix);
    until_kept(&a, |_| settled(&a));
    let (to_a, port) = (a.device(), a.gateway_port());
    a.stop_gateway();
    until_true("a offline to b", || !connected(&b, to_a));
    let copies = b.client.worktree_copies(&app_b, &fix.id).unwrap();
    let offline = Copies {
        parked: Vec::new(),
        owed: vec![to_a],
    };
    assert_eq!(copies, offline);

    remove(&b, &app_b, &fix.id);
    assert_eq!(owed(&b).len(), 1);
    assert!(fix.path.exists(), "a's copy waits for a to be back");
    a.start_gateway_on(port);
    until_true("b's removal told", || owed(&b).is_empty());
    assert!(!fix.path.exists(), "a's parked copy is gone");
    assert_eq!(a.koyo_refs(&app_a), "");
    assert_eq!(a.git(&app_a, &["branch", "--list", "fix"]), "");
}

#[test]
fn a_worktree_s_record_lists_the_hosts_that_hold_its_parked_copy_as_it_moves() {
    let (a, b, c) = trio();
    let seed = origin(&a);
    let (app_a, app_b, app_c) = (a.clone_of(&seed), b.clone_of(&seed), c.clone_of(&seed));
    let fix = a.worktree(&app_a, "fix");
    let (on_a, on_b, on_c) = (a.device(), b.device(), c.device());
    until_true("b and c connected", || {
        connected(&b, on_c) && connected(&c, on_b)
    });

    let there = moved((&a, &app_a), (&b, &app_b), &fix);
    until_kept(&a, |_| settled(&a));
    assert_eq!(parked_by_record(&b, &there.path), [on_a]);
    let port = c.gateway_port();
    c.stop_gateway();
    until_true("c offline to b", || !connected(&b, on_c));
    let copies = b.client.worktree_copies(&app_b, &fix.id).unwrap();
    let on_a_alone = Copies {
        parked: vec![on_a],
        owed: Vec::new(),
    };
    assert_eq!(copies, on_a_alone, "c holds none, online or not");
    c.start_gateway_on(port);
    until_true("c back", || connected(&b, on_c));

    let there = moved((&b, &app_b), (&c, &app_c), &there);
    until_kept(&b, |_| settled(&b));
    assert_eq!(parked_by_record(&c, &there.path), [on_a, on_b]);

    let home = moved((&c, &app_c), (&a, &app_a), &there);
    until_kept(&c, |_| settled(&c));
    assert_eq!(
        (&home.path, home.moves),
        (&fix.path, 3),
        "a's parked copy came forward"
    );
    assert_eq!(
        parked_by_record(&a, &home.path),
        [on_b, on_c],
        "and isn't parked any more"
    );
    let mut copies = a.client.worktree_copies(&app_a, &fix.id).unwrap();
    copies.parked.sort();
    let on_b_and_c = Copies {
        parked: sorted(vec![on_b, on_c]),
        owed: Vec::new(),
    };
    assert_eq!(copies, on_b_and_c);
}

#[test]
fn a_removal_a_host_s_service_failed_is_told_again_without_the_pool_changing() {
    let (a, b) = pair();
    let seed = origin(&a);
    let (app_a, app_b) = (a.clone_of(&seed), b.clone_of(&seed));
    let fix = a.worktree(&app_a, "fix");
    moved((&a, &app_a), (&b, &app_b), &fix);
    until_kept(&a, |_| settled(&a));
    a.stop_workspace();

    remove(&b, &app_b, &fix.id);
    let log = b.daemons.workspace().dir().log();
    until_true("b's telling failed", || {
        std::fs::read_to_string(&log).is_ok_and(|text| text.contains("wasn't told of a removal"))
    });
    assert_eq!(owed(&b).len(), 1);
    assert!(
        fix.path.exists(),
        "a's copy stays while its service is stopped"
    );
    assert!(connected(&b, a.device()), "a's gateway is up all along");
    a.start_workspace();
    until_true("b's removal told again", || owed(&b).is_empty());
    assert!(!fix.path.exists(), "a's parked copy is gone");
    assert_eq!(a.koyo_refs(&app_a), "");
}

#[test]
fn a_worktree_waiting_to_move_is_not_removed_until_the_move_is_cancelled() {
    let (a, b) = pair();
    let seed = origin(&a);
    let (app_a, _) = (a.clone_of(&seed), b.clone_of(&seed));
    let fix = a.worktree(&app_a, "fix");
    let on_a = a.chats();
    let chat = on_a.create(&fix.path);
    on_a.say(&chat, "Stream 10 tokens a second for 60 seconds")
        .unwrap();
    on_a.until(&chat, |thread| thread.status == Status::Working);
    let watch = a.follow(&app_a);
    a.client
        .start_move(&app_a, &fix.id, b.device(), Vec::new())
        .unwrap();
    until(&watch, |listed| {
        let moving = worktree_in(listed, &fix.id)?.moving?;
        (moving.state == MoveState::Waiting { chats: 1 }).then_some(())
    });

    let refused = removal_refused(&a, &app_a, &fix.id);
    assert_eq!(refused.code, Code::Moving);
    assert!(fix.path.exists());
    a.client.cancel_move(&app_a, &fix.id).unwrap();
    on_a.stop(&chat);
    remove(&a, &app_a, &fix.id);
    assert!(!fix.path.exists(), "removed once the move was cancelled");
}

#[test]
fn a_moving_worktree_is_not_removed() {
    let (a, b) = pair();
    let fix = Fix::on(&a, &b);
    let fifo = held_filter(&b, &fix.app_b, ("hold", "smudge"), ".env");
    fix.start(&a, &b);
    let pipe = when_read(&fifo);

    let refused = removal_refused(&a, &fix.app_a, &fix.worktree.id);
    assert_eq!(refused.code, Code::Moving);
    go(pipe);
    fix.finished(&a, &b);
}

/// New Worktree on a Mac host: a server makes a container of its own.
#[cfg(not(target_os = "linux"))]
mod from_elsewhere {
    use koyo_workspace_control::{Head, Ref, Start};

    use crate::{REMOTE, origin, pair};

    /// A new branch from `main`.
    fn from_main() -> Start {
        Start::NewBranch {
            base: Ref::Local {
                branch: "main".into(),
            },
            prefix: None,
        }
    }

    #[test]
    fn new_worktree_on_a_host_without_the_project_brings_its_base_from_one_that_has_it() {
        let (a, b) = pair();
        let app = a.clone_of(&origin(&a));
        a.git(&app, &["commit", "-q", "--allow-empty", "-m", "on a alone"]);
        let tip = a.git(&app, &["rev-parse", "main"]);
        let key = a.client.projects().unwrap()[0].key.clone();

        let made = (b.client)
            .create_worktree_from(&key, "feature", from_main(), a.device(), Vec::new())
            .unwrap();
        let repository = b.root.join("d/workspace/repositories/app.git");
        assert_eq!((&made.project.path, &made.project.key), (&repository, &key));
        let origin = b.git(&repository, &["remote", "get-url", "origin"]);
        assert_eq!(origin.trim(), REMOTE);
        assert_eq!(made.worktree.path, b.root.join("w/app/feature"));
        assert_eq!(made.worktree.head, Head::Branch("feature".into()));
        assert_eq!(b.git(&made.worktree.path, &["rev-parse", "HEAD"]), tip);
        let projects = b.client.projects().unwrap();
        assert_eq!(projects.len(), 1);
        let listed = b.client.worktrees(&repository).unwrap().worktrees;
        assert!(
            listed
                .iter()
                .any(|worktree| worktree.id == made.worktree.id)
        );

        let again = (b.client)
            .create_worktree_from(&key, "second", from_main(), a.device(), Vec::new())
            .unwrap();
        assert_eq!(
            again.project.path, repository,
            "made where the project is now"
        );
        assert_eq!(b.git(&again.worktree.path, &["rev-parse", "HEAD"]), tip);
    }

    #[test]
    fn new_worktree_on_a_host_with_the_project_brings_its_base_from_the_host_it_is_read_on() {
        let (a, b) = pair();
        let seed = origin(&a);
        let (app_a, app_b) = (a.clone_of(&seed), b.clone_of(&seed));
        a.git(
            &app_a,
            &["commit", "-q", "--allow-empty", "-m", "on a alone"],
        );
        let (tip, mine) = (
            a.git(&app_a, &["rev-parse", "main"]),
            b.git(&app_b, &["rev-parse", "main"]),
        );
        let key = a.client.projects().unwrap()[0].key.clone();

        let made = (b.client)
            .create_worktree_from(&key, "feature", from_main(), a.device(), Vec::new())
            .unwrap();
        assert_eq!(
            made.project.path, app_b,
            "made in b's repository of the project"
        );
        assert_eq!(made.worktree.head, Head::Branch("feature".into()));
        assert_eq!(
            b.git(&made.worktree.path, &["rev-parse", "HEAD"]),
            tip,
            "from a's main"
        );
        assert_eq!(
            b.git(&app_b, &["rev-parse", "main"]),
            mine,
            "b's main stays as it was"
        );
        assert_eq!(b.koyo_refs(&app_b), "", "and nothing of the fetch stays");

        let local = (b.client)
            .create_worktree_from(&key, "local", from_main(), b.device(), Vec::new())
            .unwrap();
        assert_eq!(
            b.git(&local.worktree.path, &["rev-parse", "HEAD"]),
            mine,
            "read on b"
        );
    }
}
