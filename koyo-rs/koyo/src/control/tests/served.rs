//! App control as its server serves it: a client on a connection opens a session, which the UI
//! thread welcomes, and calls in it; a call naming no session is refused before anything is
//! asked; a session through the gateway is the device it names, and none other is taken there,
//! or the Cloud chat a call names on that device, which the window shows on it, each call in it
//! naming that chat; a follow is told the state now, then each change; a session let go ends
//! what it followed. The test thread answers what the server hands the UI thread, as the app's
//! loop would, while a thread of the client's own makes the calls.

use std::sync::mpsc;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::oneshot;
use futures::executor::block_on;
use futures::future::{Either, select};
use gpui_kit::TestAppContext;
use koyo_app_api::ops::app::AppStatus;
use koyo_app_api::ops::settings::{SettingsSet, SettingsSetInput};
use koyo_app_api::ops::shared::NoInput;
use koyo_app_api::ops::tab::{TabList, TabListInput};
use koyo_app_api::rpc::Client;
use koyo_app_api::{ClientInfo, ErrorCode, Introduction, Scope};
use koyo_proto::app::v1 as pb;
use koyo_proto::app::v1::app_service_client::AppServiceClient;
use koyo_proto::app::v1::tabs_service_client::TabsServiceClient;
use koyo_gateway_control::DeviceId;
use koyo_rpc::{Accepted, CALLER_HEADER, CHAT_HEADER};
use koyo_term_control::Status;
use serde_json::json;

use super::{Rig, allow, call, controlled, terminal};
use crate::chat::tests::stand_in::{Call, Reply, StandIn as ChatHost, until};
use crate::chat::tests::summary;
use crate::control::follows::BATCH;
use crate::control::rpc::{self, Reached};
use crate::control::{Control, Request, handle};
use crate::hosts;
use crate::place::{HostId, Seat};
use crate::test_support::{repo, select as show, terminal_record};

/// Answers the next request the server hands the UI thread, the sessions' ending it tells as
/// well answered on the way; fails once the thread making them has ended, `done` dropped,
/// instead of waiting for a request that won't come.
pub(super) fn answer_next(rig: &mut Rig, done: &mut oneshot::Receiver<()>, cx: &mut TestAppContext) {
    loop {
        let request = match block_on(select(rig.requests.next(), &mut *done)) {
            Either::Left((Some(request), _)) => request,
            Either::Left((None, _)) => panic!("app control's channel closed"),
            Either::Right(_) => panic!("the thread ended without the request awaited"),
        };
        let ended = matches!(request, Request::Ended { .. });
        cx.update(|cx| handle(request, cx));
        cx.run_until_parked();
        if !ended {
            return;
        }
    }
}

/// A server of app control handing what it's asked to the rig's channel, as the app's.
fn server(cx: &TestAppContext) -> Accepted<Reached> {
    let requests = cx.read(|cx| Control::get(cx).requests.clone());
    koyo_rpc::serve::standing(move |reached: &Reached| rpc::routes(reached, &requests)).unwrap()
}

/// Who an agent in Koyo terminal `handle` says it is.
fn in_terminal(handle: &str) -> Introduction {
    Introduction {
        terminal: Some(handle.into()),
        ..Introduction::new(ClientInfo {
            name: "koyo app".into(),
            version: "test".into(),
        })
    }
}

#[gpui_kit::test]
fn a_session_is_opened_and_its_calls_are_answered(cx: &mut TestAppContext) {
    let root = repo("control-served", &[("README.md", "hi\n")]);
    let mut rig = controlled("control-served", &[&root], cx);
    let record = terminal_record("term_1", &root.to_string_lossy(), Status::Prompt, "");
    cx.update(|cx| Control::get_mut(cx).test_terminals.push(record));
    let server = server(cx);
    let pipe = server.connect(Reached::Socket).unwrap();
    let (done, mut finished) = oneshot::channel::<()>();
    let calling = std::thread::spawn(move || {
        let _done = done;
        let client = Client::open(pipe, in_terminal("term_1")).unwrap();
        let grant = client.grant().to_vec();
        let status = client.call::<AppStatus>(NoInput {}, None).unwrap();
        (grant, status)
    });
    for _ in 0..2 {
        answer_next(&mut rig, &mut finished, cx);
    }
    let (grant, status) = calling.join().unwrap();
    assert_eq!(grant, Scope::AGENT.to_vec());
    assert!(status.window_open);
    let ended = block_on(rig.requests.next()).expect("the session says it ended");
    assert!(matches!(ended, Request::Ended { .. }));
}

#[gpui_kit::test]
fn a_call_naming_no_session_is_refused_before_anything_is_asked(cx: &mut TestAppContext) {
    let root = repo("control-served-unnamed", &[("README.md", "hi\n")]);
    let mut rig = controlled("control-served-unnamed", &[&root], cx);
    let server = server(cx);
    let pipe = server.connect(Reached::Socket).unwrap();
    let runtime = koyo_rpc::runtime().unwrap();
    let refused = runtime.block_on(async move {
        let (channel, _ended) = koyo_rpc::channel::on(pipe).await.unwrap();
        let asked = pb::ListTabsRequest::default();
        TabsServiceClient::new(channel).list_tabs(asked).await.unwrap_err()
    });
    assert_eq!(refused.code(), tonic::Code::Unauthenticated, "{refused:?}");
    assert!(rig.requests.try_recv().is_err(), "the UI thread was asked nothing");
}

#[gpui_kit::test]
fn a_follow_is_told_the_state_now_then_each_change_and_ends_with_its_session(
    cx: &mut TestAppContext,
) {
    let root = repo("control-served-follow", &[("README.md", "hi\n")]);
    let mut rig = controlled("control-served-follow", &[&root], cx);
    show(&rig.shell, &root, cx);
    allow("Claude Code", &Scope::DEFAULT_GRANT, cx);
    let server = server(cx);
    let pipe = server.connect(Reached::Socket).unwrap();
    let (states, heard) = mpsc::channel();
    let (done, mut followed) = oneshot::channel::<()>();
    let (stop, stopped) = mpsc::channel::<()>();
    let following = std::thread::spawn(move || {
        let _done = done;
        let introduction = Introduction::new(ClientInfo {
            name: "Claude Code".into(),
            version: "test".into(),
        });
        let client = Client::open(pipe, introduction).unwrap();
        let input = TabListInput::default();
        let following = client
            .follow::<TabList>(input, move || {
                let _ = states.send(());
            })
            .unwrap();
        following.latest().expect("the state now");
        let refused = client.call::<SettingsSet>(SettingsSetInput::default(), None);
        let _ = stopped.recv();
        (following.latest(), refused)
    });
    for _ in 0..3 {
        answer_next(&mut rig, &mut followed, cx);
    }
    call(&terminal("term_1"), "tab_open", json!({ "kind": "chat" }), cx).unwrap();
    call(&terminal("term_1"), "tab_open", json!({ "kind": "chat" }), cx).unwrap();
    cx.executor().advance_clock(BATCH);
    cx.run_until_parked();
    heard.recv_timeout(Duration::from_secs(10)).expect("the change");
    assert!(heard.try_recv().is_err(), "two changes, one state");
    stop.send(()).unwrap();
    let (changed, refused) = following.join().unwrap();
    let listed = call(&terminal("term_1"), "tab_list", json!({}), cx).unwrap();
    let now = listed["worktrees"][0]["tabs"].as_array().unwrap().len();
    assert_eq!(changed.expect("the latest state").worktrees[0].tabs.len(), now);
    assert_eq!(refused.unwrap_err().refusal(), Some(ErrorCode::ScopeDenied), "the session's own grant");
    let ended = block_on(rig.requests.next()).expect("the session says it ended");
    cx.update(|cx| handle(ended, cx));
    assert_eq!(cx.update(|cx| Control::get_mut(cx).hub.followers()), 0);
}

/// Opens a session through `pipe` as the gateway passes one on, naming `caller` in
/// `koyo-caller`, or naming none: the grant it's welcomed with, or the refusal's code.
fn open_passed_on(
    pipe: std::os::unix::net::UnixStream,
    caller: Option<&'static str>,
) -> Result<Vec<Scope>, tonic::Code> {
    let runtime = koyo_rpc::runtime().unwrap();
    runtime.block_on(async move {
        let (channel, _ended) = koyo_rpc::channel::on(pipe).await.unwrap();
        let introduction = Introduction::new(ClientInfo {
            name: "iPhone".into(),
            version: "test".into(),
        });
        let mut request = tonic::Request::new(pb::OpenSessionRequest::from(introduction));
        if let Some(caller) = caller {
            request.metadata_mut().insert(CALLER_HEADER, caller.parse().unwrap());
        }
        let opened = AppServiceClient::new(channel).open_session(request).await;
        let mut stream = opened.map_err(|refused| refused.code())?.into_inner();
        let first = stream.message().await.map_err(|refused| refused.code())?;
        let Some(pb::open_session_response::Kind::Welcome(welcome)) = first.unwrap().kind else {
            panic!("no welcome");
        };
        Ok(koyo_app_api::Welcome::try_from(welcome).unwrap().grant)
    })
}

#[gpui_kit::test]
fn a_session_through_the_gateway_is_the_device_it_names_and_no_other_caller(
    cx: &mut TestAppContext,
) {
    let root = repo("control-served-gateway", &[("README.md", "hi\n")]);
    let mut rig = controlled("control-served-gateway", &[&root], cx);
    let server = server(cx);
    let refused = [
        (None, tonic::Code::Unauthenticated),
        (Some("container cl-node-a1"), tonic::Code::PermissionDenied),
    ];
    for (named, code) in refused {
        let pipe = server.connect(Reached::Gateway).unwrap();
        assert_eq!(open_passed_on(pipe, named), Err(code), "{named:?}");
    }
    assert!(rig.requests.try_recv().is_err(), "the UI thread was asked nothing");

    let pipe = server.connect(Reached::Gateway).unwrap();
    let (done, mut finished) = oneshot::channel::<()>();
    let opening = std::thread::spawn(move || {
        let _done = done;
        open_passed_on(pipe, Some("device 00ff"))
    });
    answer_next(&mut rig, &mut finished, cx);
    assert_eq!(opening.join().unwrap(), Ok(Scope::DEVICE.to_vec()));
}

/// The server whose key is `[7; 32]`, in the pool with its agent host's chat `0001` in its
/// checkout at the rig's project, which the window lists: its key in hex.
fn a_server_with_a_cloud_chat(rig: &Rig, root: &std::path::Path, cx: &mut TestAppContext) -> (String, ChatHost) {
    let cwd = root.to_owned();
    let there = ChatHost::start("control-served-cloud-host", move |call: &Call| match call.method {
        "FollowThreads" => Reply::of(json!([summary("0001", &cwd, "Ledger", true)])),
        _ => Reply::of(json!({})),
    });
    let key = DeviceId::from_bytes([7; 32]);
    cx.update(|cx| hosts::set_members(cx, vec![there.member(key, "vmi")]));
    let member = HostId::Member(key);
    rig.shell.update(cx, |shell, cx| {
        let worktrees = koyo_git::Repo::open(&koyo_git::Place::Here, root)
            .unwrap()
            .worktrees()
            .unwrap();
        let seat = Seat {
            host: member,
            path: root.to_owned(),
        };
        (shell.shared).update(cx, |shared, _| shared.workspace.list_stand_in(seat, worktrees));
    });
    cx.run_until_parked();
    let chats = rig.shell.read_with(cx, |shell, cx| {
        shell.shared.read(cx).chat_tabs.of(&member).unwrap().clone()
    });
    chats.update(cx, crate::chat::Chats::connect);
    let id = koyo_agent::ids::ThreadId("0001".into());
    until(cx, "the window shows the server's chat", |cx| {
        rig.shell.read_with(cx, |shell, cx| {
            shell.shared.read(cx).workspace.find_chat_pane(member, &id).is_some()
        })
    });
    (key.to_string(), there)
}

/// What three calls in a session are answered: each `Ok`, or its refusal's code.
type Answers = [Result<(), tonic::Code>; 3];

/// What a session opened through `pipe` as the gateway passes on the Cloud chat `chat` of the
/// server `server` is welcomed with, or the refusal's code; and, welcomed, what each of its calls
/// of the app's status is answered, naming the chat, naming none, and naming another.
fn as_a_cloud_chat(
    pipe: std::os::unix::net::UnixStream,
    (server, chat): (&str, &str),
) -> Result<(Vec<Scope>, Answers), tonic::Code> {
    let caller = format!("device {server}");
    let runtime = koyo_rpc::runtime().unwrap();
    runtime.block_on(async move {
        let (channel, _ended) = koyo_rpc::channel::on(pipe).await.unwrap();
        let mut app = AppServiceClient::new(channel);
        let named = |request: &mut tonic::metadata::MetadataMap, chat: Option<&str>| {
            request.insert(CALLER_HEADER, caller.parse().unwrap());
            if let Some(chat) = chat {
                request.insert(CHAT_HEADER, format!("chat {chat}").parse().unwrap());
            }
        };
        let introduction = Introduction::new(ClientInfo {
            name: "claude-code".into(),
            version: "test".into(),
        });
        let mut opening = tonic::Request::new(pb::OpenSessionRequest::from(introduction));
        named(opening.metadata_mut(), Some(chat));
        let opened = app.open_session(opening).await;
        let mut stream = opened.map_err(|refused| refused.code())?.into_inner();
        let first = stream.message().await.map_err(|refused| refused.code())?;
        let Some(pb::open_session_response::Kind::Welcome(welcome)) = first.unwrap().kind else {
            panic!("no welcome");
        };
        let mut answers = Vec::new();
        for named_chat in [Some(chat), None, Some("0002")] {
            let mut asked = tonic::Request::new(pb::GetAppStatusRequest {});
            named(asked.metadata_mut(), named_chat);
            (asked.metadata_mut()).insert("koyo-session", welcome.session.parse().unwrap());
            answers.push(app.get_app_status(asked).await.map(drop).map_err(|refused| refused.code()));
        }
        let grant = koyo_app_api::Welcome::try_from(welcome).unwrap().grant;
        Ok((grant, [answers[0], answers[1], answers[2]]))
    })
}

#[gpui_kit::test]
fn a_session_through_the_gateway_naming_a_cloud_chat_is_that_chat_on_its_server_while_the_window_shows_it(
    cx: &mut TestAppContext,
) {
    let root = repo("control-served-cloud", &[("README.md", "hi\n")]);
    let mut rig = controlled("control-served-cloud", &[&root], cx);
    let (key, _host) = a_server_with_a_cloud_chat(&rig, &root, cx);
    let served = server(cx);

    let pipe = served.connect(Reached::Gateway).unwrap();
    let (done, mut finished) = oneshot::channel::<()>();
    let unknown = key.clone();
    let opening = std::thread::spawn(move || {
        let _done = done;
        as_a_cloud_chat(pipe, (&unknown, "0002"))
    });
    answer_next(&mut rig, &mut finished, cx);
    assert_eq!(opening.join().unwrap().err(), Some(tonic::Code::NotFound), "a chat the window doesn't show");

    let pipe = served.connect(Reached::Gateway).unwrap();
    let (done, mut finished) = oneshot::channel::<()>();
    let opening = std::thread::spawn(move || {
        let _done = done;
        as_a_cloud_chat(pipe, (&key, "0001"))
    });
    for _ in 0..2 {
        answer_next(&mut rig, &mut finished, cx);
    }
    let (grant, answers) = opening.join().unwrap().unwrap();
    assert_eq!(grant, Scope::AGENT.to_vec(), "the chat's agent, not the person on the server");
    assert_eq!(
        answers,
        [Ok(()), Err(tonic::Code::Unauthenticated), Err(tonic::Code::Unauthenticated)],
        "each call in the session names its chat"
    );
}
