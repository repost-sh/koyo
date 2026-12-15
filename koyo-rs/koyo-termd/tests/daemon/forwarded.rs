//! The daemon's forwarded socket, where the gateway passes the pool's devices' calls, each naming
//! its caller in `koyo-caller`: a session opened there is the device's, and one that names no
//! caller is refused.

use koyo_proto::term::v1 as pb;
use koyo_proto::term::v1::terminal_service_client::TerminalServiceClient;
use koyo_rpc::CALLER_HEADER;
use koyo_term_control::ClientKind;
use tonic::{Code, Request};

use super::{StopOnDrop, connect, hello, test_dir};

#[test]
fn a_session_opens_on_the_forwarded_socket_only_for_a_named_caller() {
    let dir = test_dir("forwarded");
    let _stop = StopOnDrop(dir.clone());
    drop(connect(&dir, ClientKind::Cli));
    let pipe = koyo_daemon::connect(&dir.daemon().forwarded()).unwrap();
    let asked = pb::WatchRequest::from(&hello(ClientKind::Cli, None));
    let (named, unnamed) = koyo_rpc::runtime().unwrap().block_on(async move {
        let (channel, _) = koyo_rpc::channel::on(pipe).await.unwrap();
        let mut client = TerminalServiceClient::new(channel);
        let mut named = Request::new(asked.clone());
        (named.metadata_mut()).insert(CALLER_HEADER, "device 00ff".parse().unwrap());
        let mut watching = client.watch(named).await.unwrap().into_inner();
        let welcome = watching.message().await;
        let unnamed = client.watch(asked).await.map(drop);
        (welcome, unnamed)
    });
    let welcome = named.unwrap().unwrap();
    assert!(
        matches!(welcome.kind, Some(pb::watch_response::Kind::Welcome(_))),
        "a named caller's session didn't open: {welcome:?}"
    );
    let refused = unnamed.unwrap_err();
    assert_eq!(refused.code(), Code::Unauthenticated, "{refused:?}");
}
