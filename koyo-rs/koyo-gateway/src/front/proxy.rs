//! A member's calls passed on to the daemons (DESIGN 1.4), and a container's through its door
//! (`crate::doors`): each call of a package the forward table names goes to that daemon's
//! forwarded socket, every `koyo-caller` it came with removed and the caller the connection is of
//! written in their place, `device <key>` or `container <name>`, so the daemon takes the call for
//! the device the handshake proved, or the container whose door took it, and no other. The answer comes back as it is: streams, trailers,
//! `grpc-timeout` and cancellation, a reset downstream resetting the call upstream. Flow control is
//! HTTP/2's on both legs, so a slow reader slows its daemon's sending, end to end.
//!
//! Each connection has an HTTP/2 connection of its own to each daemon it calls, opened at its first
//! call of that package and again at the first after it ended, and closed with the connection, so
//! the daemon sees its caller's sessions, leases and streams end with it.
//! A package the table doesn't name answers `UNIMPLEMENTED`, gRPC's own answer for a service it
//! doesn't have; a daemon whose socket refuses, `UNAVAILABLE` `ERROR_CODE_SERVICE_DOWN`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use hyper::body::Incoming;
use hyper::client::conn::http2::SendRequest;
use hyper::header::HeaderValue;
use hyper::{Request, Response};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use koyo_pool_api::convert::refusal;
use koyo_pool_api::failure::{ErrorCode, Failure};
use koyo_rpc::{CALLER_HEADER, Caller};
use tokio::net::UnixStream;
use tokio::sync::{Mutex, watch};
use tonic::Status;
use tonic::body::Body;

use crate::gateway::Gateway;

/// A connection's calls to the daemons.
#[derive(Clone)]
pub struct Proxy {
    gateway: Arc<Gateway>,
    /// The caller each call names: the member's key, or the container's name.
    caller: Option<HeaderValue>,
    /// The connection to each package's daemon, opened at its first call.
    daemons: Arc<Mutex<HashMap<String, SendRequest<Incoming>>>>,
    /// Changes once the connection ended, which ends those to the daemons.
    ended: watch::Receiver<()>,
}

impl Proxy {
    /// The calls of `caller`'s connection, until `ended` says it ended.
    pub fn new(gateway: &Arc<Gateway>, caller: &Caller, ended: watch::Receiver<()>) -> Proxy {
        let header = caller.header();
        Proxy {
            gateway: Arc::clone(gateway),
            caller: header.and_then(|header| HeaderValue::from_str(&header).ok()),
            daemons: Arc::default(),
            ended,
        }
    }

    /// The answer to `request`, a call of `package`, from its daemon.
    pub async fn pass(&self, package: &str, mut request: Request<Incoming>) -> Response<Body> {
        let Some(socket) = self.gateway.config.forwards.get(package) else {
            let unoffered = format!("This host serves no {package}.");
            return Status::unimplemented(unoffered).into_http();
        };
        let Some(caller) = &self.caller else {
            return Status::internal("the caller doesn't go in a header").into_http();
        };
        request.headers_mut().insert(CALLER_HEADER, caller.clone());
        let mut sending = match self.daemon(package, socket).await {
            Ok(sending) => sending,
            Err(error) => return down(package, socket, &error),
        };
        match sending.send_request(request).await {
            Ok(response) => response.map(Body::new),
            Err(error) => down(package, socket, &error),
        }
    }

    /// The connection to the daemon of `package`, at `socket`: the one open, or a new one.
    async fn daemon(&self, package: &str, socket: &Path) -> Result<SendRequest<Incoming>, String> {
        let mut daemons = self.daemons.lock().await;
        if let Some(sending) = daemons.get(package).filter(|sending| !sending.is_closed()) {
            return Ok(sending.clone());
        }
        let stream = (UnixStream::connect(koyo_daemon::socket_address(socket)).await)
            .map_err(|error| error.to_string())?;
        let (sending, connection) = hyper::client::conn::http2::Builder::new(TokioExecutor::new())
            .timer(TokioTimer::new())
            .handshake::<_, Incoming>(TokioIo::new(stream))
            .await
            .map_err(|error| error.to_string())?;
        let mut ended = self.ended.clone();
        tokio::spawn(async move {
            tokio::select! {
                served = connection => {
                    if let Err(error) = served {
                        log::debug!("a connection to a daemon ended: {error}");
                    }
                }
                _ = ended.changed() => {}
            }
        });
        daemons.insert(package.to_owned(), sending.clone());
        Ok(sending)
    }
}

/// The package a call's path names, as `koyo.term.v1` of `/koyo.term.v1.TermService/Watch`.
pub fn package(path: &str) -> &str {
    let service = path
        .trim_start_matches('/')
        .split('/')
        .next()
        .unwrap_or_default();
    service
        .rsplit_once('.')
        .map_or(service, |(package, _)| package)
}

/// The trailers-only answer of a daemon that didn't take a call of `package`, at `socket`.
fn down(package: &str, socket: &Path, error: &dyn std::fmt::Display) -> Response<Body> {
    let daemon = (socket.file_name())
        .and_then(|name| name.to_str())
        .and_then(|name| name.split('.').next())
        .unwrap_or(package);
    let failure = Failure::new(
        ErrorCode::ServiceDown {
            package: package.to_owned(),
        },
        format!("{daemon} isn't running on this host: {error}"),
    );
    refusal(&failure).into_http()
}

#[cfg(test)]
mod tests {
    use super::package;

    #[test]
    fn a_calls_package_is_its_service_name_less_the_last_word() {
        assert_eq!(package("/koyo.term.v1.TermService/Watch"), "koyo.term.v1");
        assert_eq!(package("/grpc.health.v1.Health/Check"), "grpc.health.v1");
        assert_eq!(package("/"), "");
    }
}
