//! A client of a later release whose call the daemon lacks: the daemon answers it
//! `UNIMPLEMENTED`, so the client is told the daemon is behind and the release it needs. And a
//! daemon of another build stopped for this one: asked to when it takes the client's session,
//! signalled through its lock's pid otherwise, and its terminals remembered for the daemon
//! started next, each saying whether the daemon was stopped under it or died. A daemon asked to stop answers the requests it took before it goes,
//! refuses those it's asked after, saying it's stopping, doesn't wait on a program it's making
//! ready or on one that reads nothing, and answers a request it took before it lets its sessions
//! go, within the stop's deadline, whatever its client asks meanwhile.

use std::io::Write as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use koyo_daemon::login::LOGIN_LIMIT;
use koyo_rpc::Origin;
use tonic::service::Routes;
use koyo_term_control::{
    ClientError, ClientKind, Connection, Hello, Naming, OpenRequest, OwnDaemon, Place, Program,
    Selector, Status, TermDir, TerminalRecord,
};

use super::{DAEMON, Shows as _, StopOnDrop, WAIT, connect, hello, test_dir, wait_until};

/// A stand-in for a daemon of a release before every call of this one's: a server set as every
/// daemon's is, serving none of the terminal service, on `socket`.
fn behind_at(socket: &Path) {
    let listener = UnixListener::bind(socket).unwrap();
    let (accepted, incoming) = koyo_rpc::serve::accepted();
    let serving = koyo_rpc::serve::serve(incoming, |_| Routes::default(), std::future::pending());
    koyo_rpc::runtime().unwrap().spawn(serving);
    std::thread::spawn(move || accepted.hand_every(&listener, &Origin::Here));
}

#[test]
fn a_call_the_daemon_lacks_tells_the_client_the_daemon_is_behind_and_the_release_it_needs() {
    let dir = test_dir("upgrade-behind");
    let socket = dir.root().parent().unwrap().join("behind.sock");
    behind_at(&socket);
    let later = Hello::new(ClientKind::App, "test", "99.0.0");
    match Connection::on(UnixStream::connect(&socket).unwrap(), &later) {
        Err(ClientError::Behind(behind)) => {
            assert_eq!(behind.needs, "99.0.0");
            assert_eq!(behind.to_string(), "This host needs Koyo 99.0.0 or later");
        }
        other => panic!("{:?}", other.map(|(connection, _)| connection.welcome().clone())),
    }
}

/// A terminal's program outlives its daemon, stopped by a signal or killed: the daemon started
/// next takes it back from its holder, the same process, what it printed while no daemon ran on
/// its screen, and what's typed reaching it (`DESIGN` holders 4.1).
#[test]
fn a_terminals_program_outlives_its_daemon_stopped_or_killed_and_is_taken_back() {
    let dir = test_dir("upgrade-held");
    let _stop = StopOnDrop(dir.clone());
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let echoing = [
        "/bin/sh",
        "-c",
        "echo ready; sleep 1; echo meanwhile; while read line; do echo said:$line; done",
    ];
    let before = connect(&dir, ClientKind::App);
    let (stopped, _) = before.open("stopped", &cwd, &echoing, false);
    let stopped_pid = before.record(&stopped.handle).pid;
    signal(&dir, libc::SIGTERM);
    wait_until("the stopped daemon to let go of its socket", || {
        !dir.socket().exists()
    });
    std::thread::park_timeout(Duration::from_secs(2));

    let between = connect(&dir, ClientKind::App);
    let (killed, _) = between.open("killed", &cwd, &echoing, false);
    let killed_pid = between.record(&killed.handle).pid;
    let screen = |client: &super::Client, handle| client.screen(handle).lines.join("\n");
    wait_until("the stopped daemon's program's output on its screen", || {
        screen(&between, &stopped.handle).contains("meanwhile")
    });
    signal(&dir, libc::SIGKILL);
    wait_until("the killed daemon to stop answering", || {
        koyo_daemon::connect(&dir.socket()).is_err()
    });

    let after = connect(&dir, ClientKind::App);
    for (terminal, pid) in [(&stopped, stopped_pid), (&killed, killed_pid)] {
        let record = after.record(&terminal.handle);
        assert_eq!((record.status, record.pid), (Status::Running, pid), "{record:?}");
        assert!(record.exit.is_none(), "{record:?}");
        let shown = after.attach(&terminal.handle, None);
        shown.typist.input(b"again\r").unwrap();
        shown.output_until("said:again");
    }
}

/// A daemon of another build whose programs are held is replaced by this build's at once, as a
/// client connects: one host runs one build, and the program runs on, taken back.
#[test]
fn a_daemon_of_another_held_build_is_replaced_at_once_its_programs_taken_back() {
    let dir = test_dir("upgrade-replaced");
    let _stop = StopOnDrop(dir.clone());
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let echoing = ["/bin/sh", "-c", "while read line; do echo said:$line; done"];
    let before = connect(&dir, ClientKind::App);
    let (terminal, _) = before.open("held", &cwd, &echoing, false);
    let pid = before.record(&terminal.handle).pid;
    drop(before);
    let written = std::fs::read_to_string(dir.daemon().version()).unwrap();
    let ours = format!("daemon {}", koyo_term_control::DAEMON_VERSION);
    let other = format!("daemon {}", koyo_term_control::DAEMON_VERSION + 1);
    std::fs::write(dir.daemon().version(), written.replace(&ours, &other)).unwrap();

    let after = connect(&dir, ClientKind::App);
    let written = std::fs::read_to_string(dir.daemon().version()).unwrap();
    assert!(written.contains(&ours), "this build's daemon serves: {written}");
    let record = after.record(&terminal.handle);
    assert_eq!((record.status, record.pid), (Status::Running, pid), "{record:?}");
    let shown = after.attach(&terminal.handle, None);
    shown.typist.input(b"on\r").unwrap();
    shown.output_until("said:on");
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
    OwnDaemon::end(&dir, &hello(ClientKind::App, None)).unwrap();
    assert!(koyo_daemon::connect(&dir.socket()).is_err());
    OwnDaemon::end(&dir, &hello(ClientKind::App, None)).unwrap();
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
        move || connection.open(&request)
    });
    let mut reading = read_from(&head);
    let stopping = connect(&dir, ClientKind::Cli);
    let late = connect(&dir, ClientKind::Cli);
    stopping.connection.shutdown().unwrap();
    match late.connection.list_terminals(None, &[]) {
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
    assert!(opened.is_ok(), "{opened:?}");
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
    let person = connect(dir, ClientKind::App);
    let opening = std::thread::spawn(move || person.connection.open(&held_open(home)));
    (opening, read_from(&gate))
}

/// An open on a thread of its own, and how it ended.
type Opening = std::thread::JoinHandle<Result<(TerminalRecord, bool), ClientError>>;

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
    stopping.connection.shutdown().unwrap();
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

/// A daemon asked to stop answers a request it took before it lets its sessions go, whatever
/// its client asks meanwhile, which it no longer carries out: here an open whose login
/// environment a login shell its `.profile` holds up, reading a pipe this test writes once the
/// daemon let the session the stop was asked in go, and once the open's client asked for the
/// terminals. The open is refused then, as nothing starts after the stop, and the list isn't
/// answered with any. The refusal has to come within the stop's deadline, which runs from when
/// the daemon stopped taking requests, before the pipe's write: the login shell's end at once
/// leaves it most of it.
#[test]
fn a_stopping_daemon_answers_a_request_it_took_before_it_lets_its_sessions_go() {
    let dir = test_dir("upgrade-read");
    let _stop = StopOnDrop(dir.clone());
    let (opening, mut held) = opening_held_at_login(&dir);
    let stopping = connect(&dir, ClientKind::Cli);
    let late = connect(&dir, ClientKind::App);
    stopping.connection.shutdown().unwrap();
    while stopping.events.recv_timeout(WAIT).is_ok() {}
    assert!(stopping.connection.is_closed(), "the daemon never let the session go");
    let listed = late.connection.list_terminals(None, &[]);
    held.write_all(b"go\n").unwrap();
    drop(held);
    match opening.join().unwrap() {
        Err(ClientError::Protocol(error)) => assert_eq!(
            (error.message.as_str(), error.retryable),
            ("the terminal daemon is stopping", true)
        ),
        other => panic!("{other:?}"),
    }
    assert!(listed.is_err(), "{listed:?}");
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
    let shown = person.attach_ready(&terminal.handle);
    shown.typist.input(&vec![b'x'; 1 << 20]).unwrap();
    let screen = person.screen(&terminal.handle);
    assert!(
        screen.lines.iter().any(|line| line.contains("ready")),
        "{:?}",
        screen.lines
    );
    let stopping = connect(&dir, ClientKind::Cli);
    stopping.connection.shutdown().unwrap();
    wait_until("the socket to go", || !dir.socket().exists());
}
