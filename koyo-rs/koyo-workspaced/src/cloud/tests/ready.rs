//! A container Koyo starts says when its system runs (`docs/cloud.md` 3.3): the unit that says it
//! goes in before the container starts, nothing runs in it until its system has said it, the
//! project's other events, one that names nothing among them, going by meanwhile, and one that
//! stops first fails its start at once. Koyo waits once the stand-in has its pong: its client
//! answers the stand-in's ping only as it reads the events.

use std::thread;
use std::time::Duration;

use koyo_incus::StateChange;
use koyo_incus::testing::Request;

use super::*;
use crate::cloud::run::{READY_UNIT, READY_WANTED};

/// What was asked of the files and the state of the container `name`, in order: each file or
/// folder pushed, with its type, owner, mode, content type and contents, and each change of
/// state.
fn files_and_state(server: &Server, name: &str) -> Vec<String> {
    let instance = format!("/1.0/instances/{name}");
    let told = |request: &Request| {
        let header = |name: &str| request.header(name).unwrap_or_default().to_owned();
        if request.path() == format!("{instance}/state") {
            return Some(format!("state {}", request.json()["action"]));
        }
        (request.path() == format!("{instance}/files")).then(|| {
            let path = request.query("path").unwrap_or_default();
            let (kind, mode) = (header("X-Incus-type"), header("X-Incus-mode"));
            let owner = format!("{}:{}", header("X-Incus-uid"), header("X-Incus-gid"));
            let (typed, body) = (header("Content-Type"), String::from_utf8_lossy(&request.body));
            format!("push {path} {kind} {owner} {mode} {typed:?} {body:?}")
        })
    };
    server.standin.changes().iter().filter_map(told).collect()
}

#[test]
fn the_unit_that_says_the_system_runs_goes_into_a_new_container_before_it_starts() {
    let server = Server::new("cloud-ready-unit", SERVER);
    assert_eq!(server.prepare().0.readiness, Readiness::Ready);
    let unit = format!(
        "push /etc/systemd/system/koyo-ready.service file 0:0 0644 \"application/octet-stream\" {READY_UNIT:?}"
    );
    let folder = "push /etc/systemd/system/multi-user.target.d directory 0:0 0755 \"\" \"\"";
    let wanted = format!(
        "push /etc/systemd/system/multi-user.target.d/koyo.conf file 0:0 0644 \"application/octet-stream\" {READY_WANTED:?}"
    );
    let started = "state \"start\"".to_owned();
    let stopped = "state \"stop\"".to_owned();
    let expected = [unit, folder.to_owned(), wanted, started, stopped];
    assert_eq!(files_and_state(&server, CHECKER), expected);
    assert_eq!(files_and_state(&server, &base::name()), expected);
}

#[test]
fn nothing_runs_in_the_network_check_s_container_until_its_system_says_it_runs() {
    let server = Server::new("cloud-ready-held", SERVER);
    server.model.hold_ready(ENVIRONMENTS, CHECKER);
    thread::scope(|scope| {
        let preparing = scope.spawn(|| server.prepare());
        server.standin.wait_for(&format!("pong events of {ENVIRONMENTS}"));
        assert_eq!(server.model.instances(ENVIRONMENTS)[CHECKER].status, "Running");
        assert!(server.standin.execs().is_empty(), "{:?}", server.standin.execs());
        server.client(ENVIRONMENTS).create_snapshot(CHECKER, "meanwhile").unwrap();
        server.model.release_ready(ENVIRONMENTS, CHECKER);
        assert_eq!(preparing.join().unwrap().0.readiness, Readiness::Ready);
    });
    let execs = server.standin.execs();
    let first = execs.iter().find(|exec| exec.instance == CHECKER).unwrap();
    assert!(waits_for_up(&first.argv), "the check ran {first:?} first");
}

#[test]
fn a_container_that_stops_before_its_system_says_it_runs_fails_its_start_at_once() {
    let server = Server::new("cloud-ready-stopped", SERVER);
    server.model.hold_ready(ENVIRONMENTS, CHECKER);
    let (ended, prepared) = crossbeam_channel::bounded(1);
    thread::scope(|scope| {
        scope.spawn(|| ended.send(server.prepare()).unwrap());
        server.standin.wait_for(&format!("pong events of {ENVIRONMENTS}"));
        let client = server.client(ENVIRONMENTS);
        client.change_state(CHECKER, StateChange::ForceStop).unwrap();
        let (cloud, _) = prepared.recv_timeout(Duration::from_secs(20)).unwrap();
        let detail = "The network check couldn't run. The container stopped before its system \
                      said it was up."
            .to_owned();
        let storage = Step::Storage { size: FREE - 20 * GB, left: 20 * GB };
        let stopped = failed(Unready::Failed { detail }, &[storage], Some(Step::Network));
        assert_eq!(cloud.readiness, stopped);
    });
    assert!(server.standin.execs().is_empty(), "{:?}", server.standin.execs());
    assert_eq!(server.model.instances(ENVIRONMENTS), BTreeMap::new());
}
