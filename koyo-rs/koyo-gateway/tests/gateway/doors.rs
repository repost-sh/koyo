//! The containers' doors (DESIGN 4, part D): a server's gateway listens on the door of each
//! container the workspace service opened one for, and again as it starts, until it's closed. A
//! call through a door of `koyo.term.v1` or `koyo.chat.v1` reaches its daemon's forwarded socket
//! naming the container its caller, whatever it named, so the terminal daemon holds it to the
//! container's worktree (its own `door` tests) and the agent host takes a CLI chat's report only
//! of that container's chats; a call of `koyo.app.v1` naming a chat goes to the Mac whose window
//! the agent host says acts for it, that Mac's gateway naming the server its caller and keeping the
//! chat; no window acting is the app out of reach, in the agent host's words; and another
//! container's chat is refused as the agent host refuses it.

use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};

use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioIo};
use koyo_app_api::CallError;
use koyo_app_api::stand_in::{Call, Heard};
use koyo_chat_api::failure::{Code as ChatCode, Failure as ChatFailure};
use koyo_chat_api::stand_in::{Reply, StandIn as HostStandIn};
use koyo_pool_api::convert::refused;
use koyo_pool_api::failure::ErrorCode;
use koyo_proto::app::v1 as app;
use koyo_proto::app::v1::app_service_client::AppServiceClient;
use koyo_rpc::{CALLER_HEADER, CHAT_HEADER, Caller, DoorChat};
use serde_json::json;
use tonic::metadata::MetadataMap;
use tonic::transport::Channel;
use tonic::{Code, Request, Status};

use super::door::serving_app;
use super::{Host, WAIT};

const CHAT: &str = "019b2a3c-0000-7000-8000-000000000001";
/// What a process in a container says it is in every call: a device it isn't.
const POSING: &str = "device 00ff";

/// A server whose gateway passes the calls of `koyo.term.v1` and `koyo.chat.v1` to daemons of
/// the test's own, each refusing every call in words that say the caller it came as.
fn server(name: &'static str) -> Host {
    let mut host = Host::new(name);
    for (package, socket) in [
        ("koyo.term.v1", "term.forwarded.sock"),
        ("koyo.chat.v1", "chat.forwarded.sock"),
    ] {
        let socket = host.root.join(socket);
        says_its_caller(&socket);
        host.forwards.push((package, socket));
    }
    host.launch(0);
    host
}

/// A daemon on `socket` that refuses every call, its words the call's path and the caller it
/// came as.
fn says_its_caller(socket: &Path) {
    let listener = UnixListener::bind(socket).unwrap();
    listener.set_nonblocking(true).unwrap();
    let runtime = koyo_rpc::runtime().unwrap();
    let _entered = runtime.enter();
    let listener = tokio::net::UnixListener::from_std(listener).unwrap();
    runtime.spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let service = service_fn(
                |request: hyper::Request<hyper::body::Incoming>| async move {
                    let caller = (request.headers().get(CALLER_HEADER))
                        .and_then(|value| value.to_str().ok())
                        .unwrap_or("nobody");
                    let said = format!("{} as {caller}", request.uri().path());
                    Ok::<_, std::convert::Infallible>(
                        Status::aborted(said).into_http::<tonic::body::Body>(),
                    )
                },
            );
            let builder = hyper::server::conn::http2::Builder::new(TokioExecutor::new());
            tokio::spawn(builder.serve_connection(TokioIo::new(stream), service));
        }
    });
}

/// The agent host of `host`'s data folder, answering which device's window acts for a chat as
/// `acting` says of the container and the chat it's asked of.
fn agent_host(host: &Host, acting: impl Fn(&str) -> Reply + Send + Sync + 'static) -> HostStandIn {
    let dir = koyo_daemon::agent_host::dir(host.data());
    std::fs::create_dir_all(dir.root()).unwrap();
    let listener = koyo_daemon::bind(&dir.socket()).unwrap();
    HostStandIn::serve(listener, move |call| match call.method {
        "GetActingWindow" => acting(call.params["container"].as_str().unwrap_or_default()),
        other => Reply::refused(&format!("the test's agent host isn't asked {other}")),
    })
    .unwrap()
}

/// Opens the door of container `name` on `host`'s gateway, as the workspace service does.
fn open_door(host: &Host, name: &str) {
    let gateway = koyo_gateway_control::connect(&host.dir).unwrap();
    gateway.open_door(name).unwrap();
}

/// A channel through the door of container `name` on `host`.
fn through(host: &Host, name: &str) -> Channel {
    let pipe = koyo_daemon::connect(&host.dir.door(name)).unwrap();
    koyo_rpc::runtime()
        .unwrap()
        .block_on(koyo_rpc::channel::on(pipe))
        .unwrap()
        .0
}

/// The status a call of `path` with nothing in it, naming `metadata`, is answered on `channel`.
fn called(channel: Channel, path: &'static str, metadata: &[(&'static str, &str)]) -> Status {
    let mut request = Request::new(());
    for (name, value) in metadata {
        request.metadata_mut().insert(*name, value.parse().unwrap());
    }
    koyo_rpc::runtime().unwrap().block_on(async move {
        let mut grpc = tonic::client::Grpc::new(channel);
        grpc.ready().await.unwrap();
        let codec = tonic_prost::ProstCodec::<(), ()>::default();
        grpc.unary(request, path.parse().unwrap(), codec)
            .await
            .unwrap_err()
    })
}

/// What a session opened through `channel` as chat `CHAT` is answered asking the app's status: the
/// session's opening's refusal, or the call's.
fn as_the_chat(channel: Channel) -> Status {
    let chat = DoorChat::Chat(CHAT.to_owned()).header();
    let named = |mut request: Request<()>| {
        let metadata: &mut MetadataMap = request.metadata_mut();
        metadata.insert(CHAT_HEADER, chat.parse().unwrap());
        metadata.insert(CALLER_HEADER, POSING.parse().unwrap());
        Ok(request)
    };
    koyo_rpc::runtime().unwrap().block_on(async move {
        let mut app = AppServiceClient::with_interceptor(channel, named);
        let asked = app::OpenSessionRequest::from(koyo_app_api::Introduction::new(
            koyo_app_api::ClientInfo {
                name: "claude-code".into(),
                version: "test".into(),
            },
        ));
        let mut session = match app.open_session(asked).await {
            Ok(session) => session.into_inner(),
            Err(refused) => return refused,
        };
        let first = session.message().await.unwrap().unwrap();
        let Some(app::open_session_response::Kind::Welcome(welcome)) = first.kind else {
            panic!("no welcome: {first:?}");
        };
        let mut asked = Request::new(app::GetAppStatusRequest {});
        (asked.metadata_mut()).insert("koyo-session", welcome.session.parse().unwrap());
        app.get_app_status(asked).await.unwrap_err()
    })
}

#[test]
fn a_containers_terminals_and_reports_reach_their_daemons_as_the_container_and_nothing_else_passes()
{
    let server = server("doors-daemons");
    open_door(&server, "web");
    let mode = std::os::unix::fs::PermissionsExt::mode(
        &std::fs::metadata(server.dir.door("web"))
            .unwrap()
            .permissions(),
    );
    assert_eq!(mode & 0o777, 0o600);
    let (term, chat) = (
        called(
            through(&server, "web"),
            "/koyo.term.v1.TerminalService/Watch",
            &[(CALLER_HEADER, POSING)],
        ),
        called(
            through(&server, "web"),
            "/koyo.chat.v1.CliChatService/ReportCliChat",
            &[(CALLER_HEADER, POSING)],
        ),
    );
    let web = Caller::Container("web".into()).header().unwrap();
    assert_eq!(
        term.message(),
        format!("/koyo.term.v1.TerminalService/Watch as {web}")
    );
    assert_eq!(
        chat.message(),
        format!("/koyo.chat.v1.CliChatService/ReportCliChat as {web}")
    );
    for path in [
        "/koyo.workspace.v1.WorkspaceService/ListProjects",
        "/koyo.workspace.v1.EditorService/FollowEditor",
        "/koyo.pool.v1.PoolService/RemoveDevice",
    ] {
        let unoffered = called(through(&server, "web"), path, &[]);
        assert_eq!(
            unoffered.code(),
            Code::Unimplemented,
            "{path}: {unoffered:?}"
        );
    }
}

#[test]
fn an_app_call_reaches_the_mac_whose_window_acts_for_the_chat_as_that_chat() {
    let server = server("doors-app-server");
    let (mac, app) = serving_app("doors-app-mac");
    server.join(&mac);
    server.linked(&mac);
    let mac_key = mac.device().to_string();
    let _host = agent_host(&server, move |_| Reply::of(json!({ "device": mac_key })));
    open_door(&server, "web");

    let refused = as_the_chat(through(&server, "web"));
    assert_eq!(refused.message(), "the stand-in answers nothing");
    let call: Call = std::iter::from_fn(|| app.next_within(WAIT))
        .find_map(|heard| match heard {
            Heard::Call(call) => Some(call),
            Heard::Open(_) | Heard::Follow(_) => None,
        })
        .expect("the Mac's app heard the call");
    assert_eq!(call.operation, "app_status");
    assert_eq!(call.caller, Caller::Device(server.device().to_string()));
    assert_eq!(call.chat, Some(DoorChat::Chat(CHAT.to_owned())));
}

#[test]
fn with_no_window_acting_the_call_is_the_app_out_of_reach_and_another_containers_chat_is_refused() {
    let server = server("doors-none");
    let words = "No Mac with this chat open is connected to this server.";
    let _host = agent_host(&server, move |container| match container {
        "web" => Reply::failed(ChatFailure {
            retryable: true,
            ..ChatFailure::new(ChatCode::AppNotRunning, words)
        }),
        _ => Reply::failed(ChatFailure::new(
            ChatCode::NotAllowed,
            "That chat isn't one of this container's.",
        )),
    });
    open_door(&server, "web");
    open_door(&server, "billing");

    let none = as_the_chat(through(&server, "web"));
    assert_eq!(none.code(), Code::Unavailable, "{none:?}");
    assert_eq!(
        refused(&none).code,
        ErrorCode::ServiceDown {
            package: "koyo.app.v1".to_owned()
        }
    );
    assert_eq!(
        koyo_app_api::convert::refused(&none),
        CallError::AppNotRunning {
            message: words.to_owned()
        }
    );
    let another = as_the_chat(through(&server, "billing"));
    assert_eq!(another.code(), Code::PermissionDenied, "{another:?}");
    let unnamed = called(
        through(&server, "web"),
        "/koyo.app.v1.AppService/GetAppStatus",
        &[],
    );
    assert_eq!(unnamed.code(), Code::InvalidArgument, "{unnamed:?}");
}

#[test]
fn the_doors_open_are_opened_again_as_the_gateway_starts_and_a_closed_one_is_not() {
    let server = server("doors-restart");
    open_door(&server, "web");
    open_door(&server, "api");
    let gateway = koyo_gateway_control::connect(&server.dir).unwrap();
    gateway.close_door("api").unwrap();
    assert!(!server.dir.door("api").exists());
    server.stop();
    assert!(
        server.dir.door("web").exists(),
        "the folder keeps the record of the door"
    );
    server.launch(0);

    let term = called(
        through(&server, "web"),
        "/koyo.term.v1.TerminalService/Watch",
        &[],
    );
    assert!(term.message().ends_with("as container web"), "{term:?}");
    assert!(!server.dir.door("api").exists());
    let doors: Vec<PathBuf> = std::fs::read_dir(server.dir.doors())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(doors, [server.dir.door("web")]);
}
