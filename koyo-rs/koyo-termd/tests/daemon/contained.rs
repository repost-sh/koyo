//! `contained.sock`, beside the daemon's own socket: whoever connects there is held to the
//! container's worktree the agent host's line names, as an agent, whatever its hello says, while
//! a client of the daemon's own socket is as it always was; and a terminal's size is held to
//! `PIN_CELLS` for every client, each request answered.

use std::io::Write as _;
use std::os::unix::fs::PermissionsExt as _;

use koyo_term_control::{ActorKind, ClientError, ErrorCode};

use super::*;

/// A client of `dir`'s `contained.sock`, behind the agent host's `line`, saying hello as the
/// person's app would.
fn behind(dir: &TermDir, line: &str) -> Result<Client, ClientError> {
    let mut stream = koyo_daemon::connect(&dir.contained()).unwrap();
    stream.write_all(line.as_bytes()).unwrap();
    let (connection, events) = Connection::on(stream, &hello(ClientKind::App, None))?;
    let welcome = connection.welcome().clone();
    Ok(Client {
        connection,
        events,
        welcome,
    })
}

fn code<T>(answer: Result<T, ClientError>) -> Option<ErrorCode> {
    match answer {
        Err(ClientError::Protocol(error)) => Some(error.code),
        Ok(_) => None,
        Err(other) => panic!("{other}"),
    }
}

/// Whether `held` is a connection the daemon ended before any session: one whose line names no
/// container's worktree of the daemon's, which the daemon ends unread. The channel fails to
/// connect, or the session's `Watch` finds it closed, as the end comes before or after its
/// handshake.
fn refused(held: &Result<Client, ClientError>) -> bool {
    matches!(held, Err(ClientError::Offline(_) | ClientError::Closed))
}

#[test]
fn contained_sock_holds_its_clients_and_the_daemons_own_socket_is_as_it_was() {
    let dir = test_dir("contained-socket");
    let _stop = StopOnDrop(dir.clone());
    let person = connect(&dir, ClientKind::App);
    assert_eq!(person.welcome.actor.kind, ActorKind::Human);
    let mode = std::fs::metadata(dir.contained()).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);

    let held = behind(&dir, "{\"worktree\":\"/var/lib/koyo/work/web\"}\n").unwrap();
    assert_eq!(held.welcome.actor.kind, ActorKind::Agent);
    assert!(held.welcome.actor.id.starts_with("held:web:"), "{:?}", held.welcome.actor);
    assert_eq!(code(held.connection.shutdown()), Some(ErrorCode::ScopeDenied));
    assert_eq!(code(held.connection.diagnostics(1024)), Some(ErrorCode::ScopeDenied));
    let worktrees = held.connection.list_worktrees().unwrap();
    assert!(worktrees.is_empty(), "{worktrees:?}");
    let elsewhere = behind(&dir, "{\"worktree\":\"/var/lib/koyo/repository.git\"}\n");
    assert!(refused(&elsewhere), "{:?}", elsewhere.map(|held| held.welcome));

    let diagnostics = person.connection.diagnostics(1024);
    assert!(diagnostics.is_ok(), "{diagnostics:?}");
    OwnDaemon::stop(&dir, &hello(ClientKind::Cli, None)).unwrap();
    wait_until("contained.sock to go", || !dir.contained().exists());
}

#[test]
fn a_size_out_of_range_is_answered_invalid_argument_for_any_client() {
    let dir = test_dir("contained-sizes");
    let _stop = StopOnDrop(dir.clone());
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let person = connect(&dir, ClientKind::App);
    let place = Place::NoWorktree { cwd: cwd.clone() };
    let empty = OpenRequest {
        size: Some(Size::cells(0, 0)),
        ..OpenRequest::new(place, Naming::Exactly("empty".into()), Program::Shell)
    };
    let opened = person.connection.open(&empty);
    assert_eq!(code(opened), Some(ErrorCode::InvalidArgument));

    let (terminal, _) = person.open("sized", &cwd, &ECHOER, false);
    let handle = terminal.handle;
    let attach = |size| person.connection.attach(&handle, Some(size), AttachMode::Control, None);
    let attached = attach(Size::cells(1, 1));
    assert_eq!(code(attached), Some(ErrorCode::InvalidArgument));
    let shown = attach(Size::cells(60, 12)).unwrap();
    shown.typist.resize(Size::cells(1001, 24)).unwrap();
    assert_eq!(refusal(&shown).code, ErrorCode::InvalidArgument);
    shown.typist.resize(Size::cells(100, 30)).unwrap();
    let sized = |kind: &EventKind| {
        matches!(kind, EventKind::Size { size, .. } if (size.cols, size.rows) == (100, 30))
    };
    person.event_until(&handle, sized);
}

/// What the daemon refused of what `shown` sent it, within [`WAIT`].
fn refusal(shown: &Attachment) -> ProtocolError {
    let deadline = Instant::now() + WAIT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match shown.frames.recv_timeout(left) {
            Ok(Frame::Refused(error)) => return error,
            Ok(_) => {}
            Err(timeout) => panic!("nothing refused within {WAIT:?} ({timeout})"),
        }
    }
}

/// The daemon told a stand-in Incus and a layout of a test's folders, as a server's is told its
/// own: `contained.sock` takes the agent host's line for a container of that layout, and only
/// of that layout.
#[test]
fn a_daemon_told_its_incus_and_folders_holds_a_client_to_a_worktree_of_that_layout() {
    let dir = test_dir("contained-site");
    let _stop = StopOnDrop(dir.clone());
    let incus = koyo_incus::testing::Standin::here("termd-contained-site").unwrap();
    let root = dir.root().parent().unwrap();
    let (work, home) = (root.join("work"), root.join("home"));
    std::fs::create_dir_all(work.join("web")).unwrap();
    let args = [
        ("--incus", incus.socket.as_path()),
        ("--work", work.as_path()),
        ("--home", home.as_path()),
    ];
    let command = DaemonCommand {
        program: DAEMON.into(),
        args: (args.iter())
            .flat_map(|(word, path)| [(*word).to_owned(), path.display().to_string()])
            .collect(),
    };
    OwnDaemon::new(dir.clone(), command).connect().unwrap();

    let line = format!("{{\"worktree\":\"{}\"}}\n", work.join("web").display());
    let held = behind(&dir, &line).unwrap();
    assert_eq!(held.welcome.actor.kind, ActorKind::Agent);
    assert!(held.welcome.actor.id.starts_with("held:web:"), "{:?}", held.welcome.actor);
    assert!(held.connection.list_worktrees().is_ok());
    let a_servers = behind(&dir, "{\"worktree\":\"/var/lib/koyo/work/web\"}\n");
    assert!(refused(&a_servers), "{:?}", a_servers.map(|held| held.welcome));
}
