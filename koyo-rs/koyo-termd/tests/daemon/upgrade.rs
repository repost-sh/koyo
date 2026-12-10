//! Clients of another protocol (`docs/remote.md` 5.5): the daemon refuses their hello and
//! says what it speaks, so the side behind is told the release it needs. And a daemon of
//! another build stopped for this one (`docs/terminals.md` 5.1): asked to when it takes the
//! client's hello, signalled through its lock's pid when it refuses it, and its terminals
//! remembered for the daemon started next, each saying whether the daemon was stopped under it
//! or died. A daemon asked to stop answers the requests it took before it goes, refuses those
//! it's asked after, saying it's stopping, doesn't wait on a program it's making ready or on one
//! that reads nothing, and answers a request it read before it closes its connection, within
//! the stop's deadline, whatever its client writes meanwhile.

use std::io::{Read as _, Write as _};
use std::os::unix::fs::OpenOptionsExt as _;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use koyo_daemon::login::LOGIN_LIMIT;
use koyo_frame::{Behind, Side};
use koyo_term_control::client::inbox;
use koyo_term_control::{
    ClientError, ClientKind, Connection, Decoder, Hello, Message, Naming, OpenRequest, Outcome,
    OwnDaemon, PROTOCOL, Place, Program, Request, RequestBody, Response, ResponseBody, Selector,
    Status, TermDir,
};

use super::{DAEMON, StopOnDrop, WAIT, connect, hello, test_dir, wait_until};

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

/// The pipe at `path` to write, once something opened it to read.
fn read_from(path: &Path) -> std::fs::File {
    let until = Instant::now() + WAIT;
    loop {
        let writer = std::fs::OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(path);
        match writer {
            Ok(writer) => return writer,
            Err(_) if Instant::now() < until => {
                std::thread::park_timeout(Duration::from_millis(5));
            }
            Err(error) => panic!("nothing read {}: {error}", path.display()),
        }
    }
}

/// A daemon asked to stop answers the requests it took: here an open held up reading a
/// checkout's `HEAD`, a pipe this test writes only once the stop was answered. One it's asked
/// after it's stopping it refuses at once, saying so, while the open still holds the stop up:
/// the test writes the pipe only once it has the refusal, and a refusal that waited on the stop
/// would come once the stop gave up on the open, which would then go unanswered.
#[test]
fn a_daemon_asked_to_stop_answers_the_requests_it_took() {
    let dir = test_dir("upgrade-answers");
    let _stop = StopOnDrop(dir.clone());
    let checkout = dir.root().parent().unwrap().join("checkout");
    std::fs::create_dir_all(checkout.join(".git")).unwrap();
    let head = checkout.join(".git").join("HEAD");
    let made = Command::new("mkfifo").arg(&head).status();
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
    let mut reading = read_from(&head);
    let stopping = connect(&dir, ClientKind::Cli);
    let late = connect(&dir, ClientKind::Cli);
    stopping.connection.request(RequestBody::Shutdown).unwrap();
    let list = RequestBody::ListTerminals {
        worktree: None,
        status: None,
    };
    match late.connection.request(list) {
        Err(ClientError::Protocol(error)) => {
            assert_eq!(
                (error.message.as_str(), error.retryable),
                ("the terminal daemon is stopping", true)
            );
        }
        other => panic!("{other:?}"),
    }
    std::fs::write(checkout.join("HEAD.file"), "ref: refs/heads/main\n").unwrap();
    std::fs::rename(checkout.join("HEAD.file"), &head).unwrap();
    reading.write_all(b"ref: refs/heads/main\n").unwrap();
    drop(reading);

    let opened = opening.join().unwrap();
    assert!(
        matches!(opened, Ok(ResponseBody::Opened { .. })),
        "{opened:?}"
    );
    wait_until("the socket to go", || !dir.socket().exists());
}

/// Starts the daemon of `dir`, whose first login shell its `.profile` holds up reading a pipe:
/// the folder the program the test opens runs in, and the pipe's path.
fn daemon_held_at_login(dir: &TermDir) -> (PathBuf, PathBuf) {
    std::fs::create_dir_all(dir.root()).unwrap();
    let home = dir.root().parent().unwrap().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let gate = home.join("gate");
    assert!(Command::new("mkfifo").arg(&gate).status().unwrap().success());
    let profile = format!("read held < '{}'\n", gate.display());
    std::fs::write(home.join(".profile"), profile).unwrap();
    let mut daemon = Command::new(DAEMON);
    daemon.env("HOME", &home).env("SHELL", "/bin/sh");
    koyo_daemon::start(&dir.daemon(), daemon).unwrap();
    (home, gate)
}

/// What the test opens where the daemon's login shell is held up: a program that runs a while.
fn held_open(home: PathBuf) -> OpenRequest {
    let place = Place::NoWorktree { cwd: home };
    let program = Program::argv(vec!["/bin/sh".into(), "-c".into(), "sleep 30".into()]);
    OpenRequest::new(place, Naming::Exactly("readied".into()), program)
}

/// Starts the daemon of `dir` with its first login shell held up, and has a client open a
/// program there, which its login environment readies: the open, on a thread of its own, and
/// the pipe, once the login shell reads it.
fn opening_held_at_login(dir: &TermDir) -> (Opening, std::fs::File) {
    let (home, gate) = daemon_held_at_login(dir);
    let stream = koyo_daemon::connect(&dir.socket()).unwrap();
    let (tx, inbox) = inbox();
    let (person, _) = Connection::over(stream, &hello(ClientKind::App, None), tx).unwrap();
    let opening = std::thread::spawn(move || {
        let _inbox = inbox;
        person.request(RequestBody::Open(held_open(home)))
    });
    (opening, read_from(&gate))
}

/// A connection spoken by hand, which reads every frame the daemon sends it: answers to
/// requests no client waits on among them.
struct Raw {
    stream: UnixStream,
    decoder: Decoder,
}

impl Raw {
    fn connect(dir: &TermDir) -> Raw {
        let stream = koyo_daemon::connect(&dir.socket()).unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        let mut raw = Raw {
            stream,
            decoder: Decoder::new(),
        };
        raw.send(&Message::Hello(hello(ClientKind::App, None)));
        assert!(matches!(raw.next(), Some(Message::Welcome(_))));
        raw
    }

    fn send(&mut self, message: &Message) {
        let mut out = Vec::new();
        message.encode(&mut out).unwrap();
        self.stream.write_all(&out).unwrap();
    }

    /// The next frame, or `None` at the connection's end, which comes in time.
    fn next(&mut self) -> Option<Message> {
        let mut buf = [0u8; 4096];
        loop {
            if let Some(frame) = self.decoder.next_frame().unwrap() {
                return Some(Message::decode(frame).unwrap());
            }
            match self.stream.read(&mut buf) {
                Ok(0) => return None,
                Ok(n) => self.decoder.feed(&buf[..n]),
                Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => return None,
                Err(error) => panic!("the connection didn't end: {error}"),
            }
        }
    }
}

/// An open on a thread of its own, and how it ended.
type Opening = std::thread::JoinHandle<Result<ResponseBody, ClientError>>;

/// A daemon asked to stop doesn't wait on a program it's making ready to start: here its first,
/// whose login environment it reads from a login shell its `.profile` holds up, reading a pipe
/// this test writes only once the daemon is gone. It goes once the stop gave up on the open,
/// long before the login shell's read would have ended, and starts nothing after.
#[test]
fn a_daemon_asked_to_stop_doesn_t_wait_on_a_program_it_s_making_ready() {
    let dir = test_dir("upgrade-readying");
    let _stop = StopOnDrop(dir.clone());
    let (opening, mut held) = opening_held_at_login(&dir);
    let stopping = connect(&dir, ClientKind::Cli);
    stopping.connection.request(RequestBody::Shutdown).unwrap();
    let before = Instant::now() + LOGIN_LIMIT.saturating_sub(Duration::from_secs(1));
    while dir.socket().exists() && Instant::now() < before {
        std::thread::park_timeout(Duration::from_millis(10));
    }
    let gone = !dir.socket().exists();
    held.write_all(b"go\n").unwrap();
    drop(held);
    assert!(gone, "the daemon's stop waited on the login shell");
    let opened = opening.join().unwrap();
    assert!(opened.is_err(), "{opened:?}");
}

/// A daemon asked to stop answers a request it read before it closes that request's
/// connection, whatever its client writes meanwhile, which it no longer reads: here an open whose
/// login environment a login shell its `.profile` holds up, reading a pipe this test writes once
/// the daemon closed the connection the stop was asked on, and once the open's client wrote
/// another request. The open is refused then, as nothing starts after the stop; its client reads
/// that refusal, no answer to the other, and the connection's end. The refusal has to come
/// within the stop's deadline from the pipe's write, which the login shell's end at once leaves
/// it.
#[test]
fn a_stopping_daemon_answers_a_request_it_read_before_it_closes_its_connection() {
    let dir = test_dir("upgrade-read");
    let _stop = StopOnDrop(dir.clone());
    let (home, gate) = daemon_held_at_login(&dir);
    let mut person = Raw::connect(&dir);
    let open = RequestBody::Open(held_open(home));
    person.send(&Message::Request(Request { req: 1, body: open }));
    let mut held = read_from(&gate);
    let stopping = connect(&dir, ClientKind::Cli);
    stopping.connection.request(RequestBody::Shutdown).unwrap();
    while stopping.inbox.recv_timeout(WAIT).is_ok() {}
    assert!(stopping.connection.is_closed(), "the daemon never closed the connection");
    let list = RequestBody::ListTerminals {
        worktree: None,
        status: None,
    };
    person.send(&Message::Request(Request { req: 2, body: list }));
    held.write_all(b"go\n").unwrap();
    drop(held);
    let mut answers = Vec::new();
    while let Some(message) = person.next() {
        if let Message::Response(Response { req, outcome }) = message {
            answers.push(match outcome {
                Outcome::Err(error) => (req, error.message, error.retryable),
                Outcome::Ok(body) => panic!("{req} answered {body:?}"),
            });
        }
    }
    let refused = (1, "the terminal daemon is stopping".to_owned(), true);
    assert_eq!(answers, [refused]);
    wait_until("the socket to go", || !dir.socket().exists());
}

/// A program that reads nothing holds up neither its terminal nor the daemon's stop: here one in
/// raw mode given far more than its terminal holds, whose screen is read meanwhile, and the
/// daemon then asked to stop.
#[test]
fn a_program_that_reads_nothing_holds_up_neither_its_terminal_nor_the_stop() {
    let dir = test_dir("upgrade-unread");
    let _stop = StopOnDrop(dir.clone());
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let person = connect(&dir, ClientKind::App);
    let reads_nothing = ["/bin/sh", "-c", "stty raw -echo; echo ready; sleep 30"];
    let (terminal, _) = person.open("unread", &cwd, &reads_nothing, false);
    let index = person.attach_ready(&terminal.handle);
    person.connection.input(index, &vec![b'x'; 1 << 20]).unwrap();
    let screen = person.screen(&terminal.handle);
    assert!(
        screen.lines.iter().any(|line| line.contains("ready")),
        "{:?}",
        screen.lines
    );
    let stopping = connect(&dir, ClientKind::Cli);
    stopping.connection.request(RequestBody::Shutdown).unwrap();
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
