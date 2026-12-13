//! `contained.sock`, beside the daemon's own socket: whoever connects there is held to the
//! container's worktree the agent host's line names, as an agent, whatever its hello says, while
//! a client of the daemon's own socket is as it always was; and a terminal's size is held to
//! `PIN_CELLS` for every client, each request answered.

use std::os::unix::fs::PermissionsExt as _;

use koyo_term_control::{ActorKind, ClientError, ErrorCode, ResponseBody};

use super::*;

/// A client of `dir`'s `contained.sock`, behind the agent host's `line`, saying hello as the
/// person's app would.
fn behind(dir: &TermDir, line: &str) -> Result<Client, ClientError> {
    let mut stream = koyo_daemon::connect(&dir.contained()).unwrap();
    stream.write_all(line.as_bytes()).unwrap();
    let (tx, inbox) = koyo_term_control::client::inbox();
    let (connection, welcome) = Connection::over(stream, &hello(ClientKind::App, None), tx)?;
    Ok(Client {
        connection,
        inbox,
        welcome,
    })
}

fn code(answer: Result<ResponseBody, ClientError>) -> Option<ErrorCode> {
    match answer {
        Err(ClientError::Protocol(error)) => Some(error.code),
        Ok(_) => None,
        Err(other) => panic!("{other}"),
    }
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
    for request in [RequestBody::Shutdown, RequestBody::Diagnostics { log_bytes: 1024 }] {
        assert_eq!(code(held.connection.request(request)), Some(ErrorCode::ScopeDenied));
    }
    match held.connection.request(RequestBody::ListWorktrees).unwrap() {
        ResponseBody::Worktrees { worktrees } => assert!(worktrees.is_empty(), "{worktrees:?}"),
        other => panic!("{other:?}"),
    }
    let elsewhere = behind(&dir, "{\"worktree\":\"/var/lib/koyo/repository.git\"}\n");
    assert_eq!(code(elsewhere.map(|_| ResponseBody::Done)), Some(ErrorCode::InvalidArgument));

    let diagnostics = person.connection.request(RequestBody::Diagnostics { log_bytes: 1024 });
    assert!(matches!(diagnostics, Ok(ResponseBody::Diagnostics(_))), "{diagnostics:?}");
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
    let opened = person.connection.request(RequestBody::Open(empty));
    assert_eq!(code(opened), Some(ErrorCode::InvalidArgument));

    let (terminal, _) = person.open("sized", &cwd, &ECHOER, false);
    let handle = terminal.handle;
    let attach = |size| RequestBody::Attach {
        handle: handle.clone(),
        size: Some(size),
        mode: AttachMode::Control,
        since_offset: None,
    };
    let attached = person.connection.request(attach(Size::cells(1, 1)));
    assert_eq!(code(attached), Some(ErrorCode::InvalidArgument));
    person.connection.request(attach(Size::cells(60, 12))).unwrap();
    let resize = |size| RequestBody::Resize {
        handle: handle.clone(),
        size,
    };
    let wide = person.connection.request(resize(Size::cells(1001, 24)));
    assert_eq!(code(wide), Some(ErrorCode::InvalidArgument));
    match person.connection.request(resize(Size::cells(100, 30))).unwrap() {
        ResponseBody::Resized { size } => assert_eq!((size.cols, size.rows), (100, 30)),
        other => panic!("{other:?}"),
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
    assert!(matches!(
        held.connection.request(RequestBody::ListWorktrees),
        Ok(ResponseBody::Worktrees { .. })
    ));
    let a_servers = behind(&dir, "{\"worktree\":\"/var/lib/koyo/work/web\"}\n");
    assert_eq!(code(a_servers.map(|_| ResponseBody::Done)), Some(ErrorCode::InvalidArgument));
}
