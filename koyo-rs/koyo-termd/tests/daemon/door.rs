//! A container's door, which the gateway keeps: a call it passes on to the daemon's forwarded
//! socket names the container its caller (`koyo-caller: container <name>`), and its session is
//! held to that container's worktree, as an agent, whatever its hello says, while a client of
//! the daemon's own socket is as it always was; and a terminal's size is held to `PIN_CELLS`
//! for every client, each request answered.

use koyo_proto::term::v1 as pb;
use koyo_proto::term::v1::terminal_service_client::TerminalServiceClient;
use koyo_rpc::{CALLER_HEADER, Caller};
use koyo_term_control::client::SESSION_HEADER;
use koyo_term_control::convert::refused;
use koyo_term_control::{ActorKind, ClientError, ErrorCode, Welcome};
use tonic::service::Interceptor;
use tonic::service::interceptor::InterceptedService;
use tonic::transport::Channel;
use tonic::{Request, Status};

use super::*;

/// What the gateway writes on each call it passes on from the door of a container, and the
/// session the call names once the daemon made one.
#[derive(Clone)]
struct Door {
    caller: String,
    session: Option<String>,
}

impl Interceptor for Door {
    fn call(&mut self, mut request: Request<()>) -> Result<Request<()>, Status> {
        let metadata = request.metadata_mut();
        metadata.insert(CALLER_HEADER, self.caller.parse().unwrap());
        if let Some(session) = &self.session {
            metadata.insert(SESSION_HEADER, session.parse().unwrap());
        }
        Ok(request)
    }
}

type Through = TerminalServiceClient<InterceptedService<Channel, Door>>;

/// A session through the door of the container `name`, on `dir`'s forwarded socket, saying hello
/// as the person's app would: how the daemon welcomed it, and a client whose calls name it.
fn through_door(dir: &TermDir, name: &str) -> (Welcome, Through) {
    let pipe = koyo_daemon::connect(&dir.daemon().forwarded()).unwrap();
    let door = Door {
        caller: Caller::Container(name.to_owned()).header().unwrap(),
        session: None,
    };
    let asked = pb::WatchRequest::from(&hello(ClientKind::App, None));
    let runtime = koyo_rpc::runtime().unwrap();
    let (welcome, channel) = runtime.block_on(async {
        let (channel, _) = koyo_rpc::channel::on(pipe).await.unwrap();
        let mut client = TerminalServiceClient::with_interceptor(channel.clone(), door.clone());
        let mut watching = client.watch(asked).await.unwrap().into_inner();
        let first = watching.message().await.unwrap().unwrap();
        tokio::spawn(async move { while let Ok(Some(_)) = watching.message().await {} });
        let Some(pb::watch_response::Kind::Welcome(welcome)) = first.kind else {
            panic!("no welcome: {first:?}");
        };
        (Welcome::try_from(welcome).unwrap(), channel)
    });
    let named = Door {
        session: Some(welcome.session.clone()),
        ..door
    };
    (welcome, TerminalServiceClient::with_interceptor(channel, named))
}

/// The code of the refusal `answered` is, if it's one.
fn refusal_code<T>(answered: Result<T, Status>) -> Option<ErrorCode> {
    answered.err().map(|status| refused(&status).code)
}

fn code<T>(answer: Result<T, ClientError>) -> Option<ErrorCode> {
    match answer {
        Err(ClientError::Protocol(error)) => Some(error.code),
        Ok(_) => None,
        Err(other) => panic!("{other}"),
    }
}

#[test]
fn a_call_through_a_door_is_held_to_its_containers_worktree_and_the_own_socket_is_as_it_was() {
    let dir = test_dir("door-forwarded");
    let _stop = StopOnDrop(dir.clone());
    let person = connect(&dir, ClientKind::App);
    assert_eq!(person.welcome.actor.kind, ActorKind::Human);

    let (welcome, mut held) = through_door(&dir, "web");
    assert_eq!(welcome.actor.kind, ActorKind::Agent);
    assert!(welcome.actor.id.starts_with("held:web:"), "{:?}", welcome.actor);
    let runtime = koyo_rpc::runtime().unwrap();
    runtime.block_on(async {
        let shutdown = held.shutdown(pb::ShutdownRequest {}).await;
        assert_eq!(refusal_code(shutdown), Some(ErrorCode::ScopeDenied));
        let diagnostics = held.get_diagnostics(pb::GetDiagnosticsRequest { log_bytes: 1024 }).await;
        assert_eq!(refusal_code(diagnostics), Some(ErrorCode::ScopeDenied));
        let worktrees = held.list_worktrees(pb::ListWorktreesRequest {}).await.unwrap();
        assert!(worktrees.into_inner().worktrees.is_empty());
    });

    let diagnostics = person.connection.diagnostics(1024);
    assert!(diagnostics.is_ok(), "{diagnostics:?}");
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
    let attach = |size| person.connection.attach(&handle, AttachOptions::control(Some(size), None));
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
/// own: a call through the door of a container of that layout is held to that container's
/// worktree there.
#[test]
fn a_daemon_told_its_incus_and_folders_holds_a_door_call_to_a_worktree_of_that_layout() {
    let dir = test_dir("door-site");
    let _stop = StopOnDrop(dir.clone());
    let incus = koyo_incus::testing::Standin::here("termd-door-site").unwrap();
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

    let (welcome, mut held) = through_door(&dir, "web");
    assert_eq!(welcome.actor.kind, ActorKind::Agent);
    assert!(welcome.actor.id.starts_with("held:web:"), "{:?}", welcome.actor);
    let listed = koyo_rpc::runtime()
        .unwrap()
        .block_on(held.list_worktrees(pb::ListWorktreesRequest {}));
    assert!(listed.is_ok(), "{listed:?}");
}
