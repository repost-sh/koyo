//! A daemon's server, every connection its listener takes handed over by the accept loop and
//! served by services made for the listener it came on, reached by a client through a pipe,
//! which says when its connection ended.

use std::convert::Infallible;
use std::future::{Ready, ready};
use std::io::Read as _;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::task::{Context, Poll};

use koyo_rpc::call::cut_off;
use koyo_rpc::channel::Pipe;
use koyo_rpc::serve::{self, Origin, accepted};
use koyo_rpc::{CALLER_HEADER, Caller, channel};
use tonic::codegen::http::uri::PathAndQuery;
use tonic::codegen::{BoxFuture, http};
use tonic::metadata::MetadataValue;
use tonic::server::{NamedService, UnaryService};
use tonic::service::Routes;
use tonic_health::pb::HealthCheckRequest;
use tonic_health::pb::health_check_response::ServingStatus;
use tonic_health::pb::health_client::HealthClient;
use tonic_prost::ProstCodec;

/// A service that says who each call is from, made for the listener its connection came on, as
/// a daemon's services are.
#[derive(Clone)]
struct Who(Origin);

impl NamedService for Who {
    const NAME: &'static str = "koyo.test.Who";
}

impl tower::Service<http::Request<tonic::body::Body>> for Who {
    type Response = http::Response<tonic::body::Body>;
    type Error = Infallible;
    type Future = BoxFuture<Self::Response, Infallible>;

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Infallible>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, request: http::Request<tonic::body::Body>) -> Self::Future {
        let named = Named(self.0.clone());
        Box::pin(async move {
            let mut grpc = tonic::server::Grpc::new(ProstCodec::<String, ()>::default());
            Ok(grpc.unary(named, request).await)
        })
    }
}

/// Answers a call with its caller, as [`Caller::of`] reads it.
struct Named(Origin);

impl UnaryService<()> for Named {
    type Response = String;
    type Future = Ready<Result<tonic::Response<String>, tonic::Status>>;

    fn call(&mut self, request: tonic::Request<()>) -> Self::Future {
        let caller = Caller::of(&self.0, request.metadata());
        ready(caller.map(|caller| tonic::Response::new(format!("{caller:?}"))))
    }
}

/// A service that answers what its server says of the listener its connection came on, for a
/// server whose listeners are its own.
#[derive(Clone)]
struct Label(String);

impl NamedService for Label {
    const NAME: &'static str = "koyo.test.Who";
}

impl tower::Service<http::Request<tonic::body::Body>> for Label {
    type Response = http::Response<tonic::body::Body>;
    type Error = Infallible;
    type Future = BoxFuture<Self::Response, Infallible>;

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Infallible>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, request: http::Request<tonic::body::Body>) -> Self::Future {
        let said = Said(self.0.clone());
        Box::pin(async move {
            let mut grpc = tonic::server::Grpc::new(ProstCodec::<String, ()>::default());
            Ok(grpc.unary(said, request).await)
        })
    }
}

/// Answers a call with what its server said of its listener.
struct Said(String);

impl UnaryService<()> for Said {
    type Response = String;
    type Future = Ready<Result<tonic::Response<String>, tonic::Status>>;

    fn call(&mut self, _: tonic::Request<()>) -> Self::Future {
        ready(Ok(tonic::Response::new(self.0.clone())))
    }
}

/// The listeners of a server of the tests' own: its socket, and pipes it dialed, each for
/// someone.
#[derive(Clone, Debug)]
enum Listener {
    Socket,
    Dialed(String),
}

/// Who the service at the other end of `pipe` says a call naming `header` is from.
async fn who(pipe: UnixStream, header: Option<&'static str>) -> Result<String, tonic::Status> {
    let unreached = |error: tonic::transport::Error| tonic::Status::unavailable(error.to_string());
    let (channel, _ended) = channel::on(pipe).await.map_err(unreached)?;
    let mut grpc = tonic::client::Grpc::new(channel);
    grpc.ready().await.map_err(unreached)?;
    let mut request = tonic::Request::new(());
    if let Some(header) = header {
        (request.metadata_mut()).insert(CALLER_HEADER, MetadataValue::from_static(header));
    }
    let path = PathAndQuery::from_static("/koyo.test.Who/Name");
    let answered = grpc.unary(request, path, ProstCodec::<(), String>::default());
    answered.await.map(tonic::Response::into_inner)
}

#[test]
fn every_connection_a_listener_takes_is_served_and_a_pipe_reaches_it() {
    let runtime = koyo_rpc::runtime().unwrap();
    let (accepted, incoming) = accepted();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = runtime.spawn(serve::serve(incoming, |_| Routes::default(), async {
        let _ = stopped.await;
    }));
    let socket = Path::new(env!("KOYO_TARGET_DIR")).join("koyo-rpc-served.sock");
    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).unwrap();
    std::thread::spawn(move || accepted.hand_every(&listener, &Origin::Here));
    let pipe = UnixStream::connect(&socket).unwrap();
    let status = runtime.block_on(async move {
        let (channel, _ended) = channel::on(pipe).await.unwrap();
        HealthClient::new(channel)
            .check(HealthCheckRequest::default())
            .await
            .unwrap()
            .into_inner()
            .status
    });
    assert_eq!(status, ServingStatus::Serving as i32);
    stop.send(()).unwrap();
    runtime.block_on(server).unwrap();
}

#[test]
fn a_connection_is_served_as_the_listener_it_came_on_says_its_calls_are_from() {
    let runtime = koyo_rpc::runtime().unwrap();
    let (accepted, incoming) = accepted();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let routes = |origin: &Origin| Routes::new(Who(origin.clone()));
    let server = runtime.spawn(serve::serve(incoming, routes, async {
        let _ = stopped.await;
    }));
    let on = |origin: Origin| {
        let (ours, theirs) = UnixStream::pair().unwrap();
        accepted.hand(theirs, origin).unwrap();
        ours
    };
    let here = on(Origin::Here);
    let (forwarded, unnamed) = (on(Origin::Forwarded), on(Origin::Forwarded));
    runtime.block_on(async {
        assert_eq!(who(here, Some("device 00ff")).await.unwrap(), "Here");
        assert_eq!(who(forwarded, Some("device 00ff")).await.unwrap(), r#"Device("00ff")"#);
        let refused = who(unnamed, None).await.unwrap_err();
        assert_eq!(refused.code(), tonic::Code::Unauthenticated, "{refused:?}");
    });
    stop.send(()).unwrap();
    runtime.block_on(server).unwrap();
}

#[test]
fn a_channel_says_its_connection_ended_once_the_server_went() {
    let runtime = koyo_rpc::runtime().unwrap();
    let (accepted, incoming) = accepted();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = runtime.spawn(serve::serve(incoming, |_| Routes::default(), async {
        let _ = stopped.await;
    }));
    let (ours, theirs) = UnixStream::pair().unwrap();
    accepted.hand(theirs, Origin::Here).unwrap();
    let (_channel, ended) = runtime.block_on(channel::on(ours)).unwrap();
    assert!(!ended.is_ended());
    stop.send(()).unwrap();
    runtime.block_on(server).unwrap();
    runtime.block_on(ended.clone().wait());
    assert!(ended.is_ended());
}

/// The host refused nothing: a client that took it for its refusal would tell a person so, and ask no
/// more.
#[test]
fn an_answer_cut_off_midway_is_the_connections_end_and_no_refusal() {
    let runtime = koyo_rpc::runtime().unwrap();
    let accepted = serve::standing(|_: &Origin| Routes::default()).unwrap();
    let pipe = accepted.connect(Origin::Here).unwrap();
    let (cut, refused) = runtime.block_on(async {
        let (channel, ended) = channel::on(pipe).await.unwrap();
        let mut health = HealthClient::new(channel);
        let unknown = HealthCheckRequest {
            service: "koyo.test.None".into(),
        };
        let refused = health.check(unknown).await.unwrap_err();
        let watched = health.watch(HealthCheckRequest::default()).await;
        let mut answers = watched.unwrap().into_inner();
        answers.message().await.unwrap();
        ended.hang_up();
        (answers.message().await.unwrap_err(), refused)
    });
    assert!(cut_off(&cut), "{cut:?}");
    assert!(!cut_off(&refused), "{refused:?}");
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

#[test]
fn a_server_of_its_own_listeners_serves_a_pipe_whose_first_bytes_were_read_already() {
    let runtime = koyo_rpc::runtime().unwrap();
    let (accepted, incoming) = accepted::<Listener>();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let routes = |listener: &Listener| match listener {
        Listener::Socket => Routes::new(Label("socket".into())),
        Listener::Dialed(whom) => Routes::new(Label(format!("dialed for {whom}"))),
    };
    let server = runtime.spawn(serve::serve(incoming, routes, async {
        let _ = stopped.await;
    }));
    let (ours, mut theirs) = UnixStream::pair().unwrap();
    let asking = runtime.spawn(who(ours, None));
    let mut preface = [0; 24];
    theirs.read_exact(&mut preface).unwrap();
    assert_eq!(&preface, b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n");
    let dialed = Pipe::from(theirs).with_read(preface.to_vec());
    accepted.hand(dialed, Listener::Dialed("chat-7".into())).unwrap();
    let (socket, other) = UnixStream::pair().unwrap();
    accepted.hand(other, Listener::Socket).unwrap();
    runtime.block_on(async {
        assert_eq!(asking.await.unwrap().unwrap(), "dialed for chat-7");
        assert_eq!(who(socket, None).await.unwrap(), "socket");
    });
    stop.send(()).unwrap();
    runtime.block_on(server).unwrap();
}
