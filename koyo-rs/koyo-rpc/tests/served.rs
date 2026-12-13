//! A daemon's server, every connection its listener takes handed over by the accept loop,
//! reached by a client through a pipe.

use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;

use koyo_rpc::channel;
use koyo_rpc::serve::{self, Origin, accepted};
use tonic_health::pb::HealthCheckRequest;
use tonic_health::pb::health_check_response::ServingStatus;
use tonic_health::pb::health_client::HealthClient;

#[test]
fn every_connection_a_listener_takes_is_served_and_a_pipe_reaches_it() {
    let runtime = koyo_rpc::runtime().unwrap();
    let (accepted, incoming) = accepted();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = runtime.spawn(serve::server().serve_with_incoming_shutdown(incoming, async {
        let _ = stopped.await;
    }));
    let socket = Path::new(env!("KOYO_TARGET_DIR")).join("koyo-rpc-served.sock");
    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).unwrap();
    std::thread::spawn(move || accepted.hand_every(&listener, &Origin::Here));
    let pipe = UnixStream::connect(&socket).unwrap();
    let status = runtime.block_on(async move {
        let channel = channel::on(pipe).await.unwrap();
        HealthClient::new(channel)
            .check(HealthCheckRequest::default())
            .await
            .unwrap()
            .into_inner()
            .status
    });
    assert_eq!(status, ServingStatus::Serving as i32);
    stop.send(()).unwrap();
    runtime.block_on(server).unwrap().unwrap();
}

#[test]
fn a_refusal_carries_its_detail() {
    let detail = prost_types::Duration {
        seconds: 7,
        nanos: 0,
    };
    let status = koyo_rpc::detail::status(tonic::Code::FailedPrecondition, "no", &detail);
    assert_eq!(status.code(), tonic::Code::FailedPrecondition);
    assert_eq!(koyo_rpc::detail::of::<prost_types::Duration>(&status), Some(detail));
    assert_eq!(
        koyo_rpc::detail::of::<prost_types::Duration>(&tonic::Status::internal("bare")),
        None
    );
}
