//! Clients of another protocol (`docs/remote.md` 5.5): the daemon refuses their hello and
//! says what it speaks, so the side behind is told the release it needs. And a daemon of
//! another build stopped for this one (`docs/terminals.md` 5.1): asked to when it takes the
//! client's hello, signalled through its lock's pid when it refuses it, and its terminals
//! remembered for the daemon started next, each saying whether the daemon was stopped under it
//! or died. A daemon asked to stop answers the requests it took before it goes, and refuses
//! those it's asked after, saying it's stopping.

use std::io::Write as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use koyo_frame::{Behind, Side};
use koyo_term_control::client::inbox;
use koyo_term_control::{
    ClientError, ClientKind, Connection, Hello, Naming, OpenRequest, OwnDaemon, PROTOCOL, Place,
    Program, RequestBody, ResponseBody, Selector, Status, TermDir,
};

use super::{StopOnDrop, WAIT, connect, hello, test_dir, wait_until};

/// A hello from a client of Koyo `release` speaking `protocol`.
fn speaking(protocol: u32, release: &str) -> Hello {
    let mut hello = hello(ClientKind::App, None);
    hello.protocol = protocol;
    hello.client.version = release.into();
    hello
}

#[test]
fn a_hello_in_another_protocol_is_told_what_the_daemon_speaks_and_who_is_behind() {
    let dir = test_dir("upgrade-speaks");
    let _stop = StopOnDrop(dir.clone());
    let _person = connect(&dir, ClientKind::App);
    let ours = env!("CARGO_PKG_VERSION");

    let later = speaking(PROTOCOL + 1, "99.0.0");
    let (tx, _inbox) = inbox();
    let stream = koyo_daemon::connect(&dir.socket()).unwrap();
    match Connection::over(stream, &later, tx) {
        Err(ClientError::Behind(behind)) => assert_eq!(
            behind,
            Behind {
                side: Side::Host,
                needs: "99.0.0".into()
            }
        ),
        other => panic!("{:?}", other.map(|(_, welcome)| welcome)),
    }
    let (tx, _inbox) = inbox();
    let stream = koyo_daemon::connect(&dir.socket()).unwrap();
    match Connection::over(stream, &speaking(PROTOCOL - 1, "0.0.1"), tx) {
        Err(ClientError::Behind(behind)) => {
            assert_eq!(
                behind,
                Behind {
                    side: Side::Client,
                    needs: ours.into()
                }
            );
        }
        other => panic!("{:?}", other.map(|(_, welcome)| welcome)),
    }
}

#[test]
fn a_daemon_that_refuses_the_hello_is_stopped_by_its_pid() {
    let dir = test_dir("upgrade-pid");
    let _stop = StopOnDrop(dir.clone());
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let person = connect(&dir, ClientKind::App);
    let (kept, _) = person.open("kept", &cwd, &["/bin/sh", "-c", "sleep 30"], false);

    let later = speaking(PROTOCOL + 1, "99.0.0");
    OwnDaemon::stop(&dir, &later).unwrap();
    assert!(koyo_daemon::connect(&dir.socket()).is_err());

    let again = connect(&dir, ClientKind::App);
    let listed = (again.list().into_iter())
        .find(|summary| summary.record.handle == kept.handle)
        .unwrap();
    assert!(listed.record.exit.unwrap().daemon_restart);
}

#[test]
fn a_terminal_says_whether_its_daemon_was_stopped_or_restarted_under_it() {
    let dir = test_dir("upgrade-why");
    let _stop = StopOnDrop(dir.clone());
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let sleeping = ["/bin/sh", "-c", "sleep 30"];
    let before = connect(&dir, ClientKind::App);
    let (stopped, _) = before.open("stopped", &cwd, &sleeping, false);
    signal(&dir, libc::SIGTERM);
    wait_until("the stopped daemon to let go of its socket", || {
        !dir.socket().exists()
    });

    let between = connect(&dir, ClientKind::App);
    let (died, _) = between.open("died", &cwd, &sleeping, false);
    signal(&dir, libc::SIGKILL);
    wait_until("the killed daemon to stop answering", || {
        koyo_daemon::connect(&dir.socket()).is_err()
    });

    let after = connect(&dir, ClientKind::App);
    for (terminal, reason) in [
        (stopped, "the daemon was stopped"),
        (died, "the daemon restarted under it"),
    ] {
        let record = after.record(&terminal.handle);
        assert_eq!(record.status, Status::Exited);
        assert_eq!(record.status_reason, reason);
        assert!(record.exit.is_some_and(|exit| exit.daemon_restart));
    }
}

/// Sends `signal` to the daemon in `dir`, by the pid its lock holds.
fn signal(dir: &TermDir, signal: libc::c_int) {
    let pid: libc::pid_t = std::fs::read_to_string(dir.lock())
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    // SAFETY: `kill` takes a pid and a signal number, and borrows nothing.
    assert_eq!(unsafe { libc::kill(pid, signal) }, 0);
}

#[test]
fn a_daemon_that_takes_the_hello_is_asked_to_stop() {
    let dir = test_dir("upgrade-ask");
    let _stop = StopOnDrop(dir.clone());
    let _person = connect(&dir, ClientKind::App);
    OwnDaemon::stop(&dir, &hello(ClientKind::App, None)).unwrap();
    assert!(koyo_daemon::connect(&dir.socket()).is_err());
    OwnDaemon::stop(&dir, &hello(ClientKind::App, None)).unwrap();
}

/// A daemon asked to stop answers the requests it took: here an open held up reading a
/// checkout's `HEAD`, a pipe this test writes only once the stop was answered. One it's asked
/// after it's stopping it refuses, saying so.
#[test]
fn a_daemon_asked_to_stop_answers_the_requests_it_took() {
    let dir = test_dir("upgrade-answers");
    let _stop = StopOnDrop(dir.clone());
    let checkout = dir.root().parent().unwrap().join("checkout");
    std::fs::create_dir_all(checkout.join(".git")).unwrap();
    let head = checkout.join(".git").join("HEAD");
    let made = std::process::Command::new("mkfifo").arg(&head).status();
    assert!(made.unwrap().success());
    let person = connect(&dir, ClientKind::App);
    let place = Place::Worktree {
        selector: Selector::Current,
        cwd: Some(checkout.clone()),
    };
    let program = Program::argv(vec!["/bin/sh".into(), "-c".into(), "sleep 30".into()]);
    let request = OpenRequest::new(place, Naming::Exactly("held".into()), program);
    let opening = std::thread::spawn({
        let connection = Arc::clone(&person.connection);
        move || connection.request(RequestBody::Open(request))
    });
    let until = Instant::now() + WAIT;
    let mut reading = loop {
        let writer = std::fs::OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&head);
        match writer {
            Ok(writer) => break writer,
            Err(_) if Instant::now() < until => {
                std::thread::park_timeout(Duration::from_millis(5));
            }
            Err(error) => panic!("the daemon never read the checkout's HEAD: {error}"),
        }
    };
    let stopping = connect(&dir, ClientKind::Cli);
    let late = connect(&dir, ClientKind::Cli);
    stopping.connection.request(RequestBody::Shutdown).unwrap();
    let listing = std::thread::spawn({
        let connection = Arc::clone(&late.connection);
        let list = RequestBody::ListTerminals {
            worktree: None,
            status: None,
        };
        move || connection.request(list)
    });
    std::fs::write(checkout.join("HEAD.file"), "ref: refs/heads/main\n").unwrap();
    std::fs::rename(checkout.join("HEAD.file"), &head).unwrap();
    reading.write_all(b"ref: refs/heads/main\n").unwrap();
    drop(reading);

    let opened = opening.join().unwrap();
    assert!(
        matches!(opened, Ok(ResponseBody::Opened { .. })),
        "{opened:?}"
    );
    match listing.join().unwrap() {
        Err(ClientError::Protocol(error)) => {
            assert_eq!(
                (error.message.as_str(), error.retryable),
                ("the terminal daemon is stopping", true)
            );
        }
        other => panic!("{other:?}"),
    }
    wait_until("the socket to go", || !dir.socket().exists());
}

/// A snapshot is the engine's own encoding, which the protocol's number names: a new Ghostty
/// may encode it otherwise. Whoever moves the engine to another commit looks at whether its
/// snapshots changed, bumps `PROTOCOL` if they did, and pins the pair here either way.
#[test]
fn the_protocol_names_the_engine_whose_snapshots_it_carries() {
    assert_eq!(
        (PROTOCOL, koyo_term_engine::GHOSTTY_COMMIT),
        (6, "83fb95624b0439ee660c2679b43b38c8b63769cd")
    );
}
