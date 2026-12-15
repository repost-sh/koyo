//! The hosts socket, `gateway.hosts.sock` (DESIGN 1.5): how this user's processes call the
//! pool's other hosts. It's HTTP/2, each call naming its host by the key in hex as its
//! `:authority` (`koyo_rpc::channel::to_host`), and the gateway passes each on over its own
//! connection to that host (`out`), as it is, its answer back the same way. So one generated
//! client runs on a service's socket here and on a host's there, and the device's key never
//! leaves the gateway.
//!
//! A call it can't pass on is answered with a status and a `Failure`: a host that isn't a member,
//! `NOT_FOUND` `UNKNOWN_DEVICE`; a member with no address, `FAILED_PRECONDITION` `NOT_A_HOST`; one
//! that can't be reached, `UNAVAILABLE` `UNREACHABLE`; one that proved another key,
//! `FAILED_PRECONDITION` `WRONG_KEY`.

use std::convert::Infallible;
use std::os::unix::net::UnixStream;
use std::sync::Arc;

use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use koyo_gateway_control::DeviceId;
use koyo_pool_api::convert::refusal;
use koyo_pool_api::failure::{ErrorCode, Failure};
use koyo_rpc::serve::{KEEPALIVE, KEEPALIVE_TIMEOUT};
use tonic::body::Body;
use tower::ServiceExt as _;

use crate::gateway::Gateway;

/// Serves `stream`, a connection a process of this user's made to the hosts socket, on the gRPC
/// runtime until it ends.
pub fn serve(gateway: &Arc<Gateway>, stream: UnixStream) {
    let runtime = match koyo_rpc::runtime() {
        Ok(runtime) => runtime,
        Err(error) => return log::error!("couldn't serve a call to another host: {error}"),
    };
    let _entered = runtime.enter();
    let stream = stream
        .set_nonblocking(true)
        .and_then(|()| tokio::net::UnixStream::from_std(stream));
    let stream = match stream {
        Ok(stream) => stream,
        Err(error) => return log::warn!("couldn't serve a call to another host: {error}"),
    };
    let gateway = Arc::clone(gateway);
    runtime.spawn(async move {
        let mut builder = hyper::server::conn::http2::Builder::new(TokioExecutor::new());
        builder
            .timer(TokioTimer::new())
            .keep_alive_interval(KEEPALIVE)
            .keep_alive_timeout(KEEPALIVE_TIMEOUT)
            .max_concurrent_streams(None);
        let service = service_fn(move |request| pass(Arc::clone(&gateway), request));
        if let Err(error) = builder
            .serve_connection(TokioIo::new(stream), service)
            .await
        {
            log::debug!("a connection to the hosts socket ended: {error}");
        }
    });
}

/// Passes `request` on to the host its `:authority` names, and answers what it does.
async fn pass(
    gateway: Arc<Gateway>,
    request: Request<Incoming>,
) -> Result<Response<Body>, Infallible> {
    let named =
        (request.uri().authority()).and_then(|authority| authority.host().parse::<DeviceId>().ok());
    let Some(host) = named else {
        let failure = Failure::new(
            ErrorCode::UnknownDevice,
            "A call to another host names it by its key in hex.",
        );
        return Ok(refusal(&failure).into_http());
    };
    let (channel, address) = match gateway.out.channel(&gateway, host).await {
        Ok(connected) => connected,
        Err(failure) => return Ok(refusal(&failure).into_http()),
    };
    match channel.oneshot(request.map(Body::new)).await {
        Ok(response) => Ok(response),
        Err(error) => {
            let gone = Failure::new(
                ErrorCode::Unreachable { address },
                format!("The connection to {host} ended: {error}"),
            );
            Ok(refusal(&gone).into_http())
        }
    }
}
