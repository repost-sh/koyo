//! The front door's listeners and the connections they take (DESIGN 1.3): TCP on each address of
//! the network's place, a caller the network doesn't hear dropped before TLS; the handshake, with
//! both keys proven, by `koyo_rpc::tls`, a key the pool removed refused with `certificate_revoked`;
//! then the connection served as HTTP/2 to whoever proved what key, a member or a stranger.
//!
//! A caller that hasn't proven a member's key is bounded: at most [`HANDSHAKES`] connections are
//! mid-handshake or a stranger's at once, one more dropped as it's taken, the handshake within
//! `koyo_rpc::tls::HANDSHAKE_WITHIN`, and a stranger's connection, which carries one `Join`, ends
//! once that call does, or after [`JOIN_WITHIN`]. A member's connection is kept while the member
//! is (`Gateway::enlist`), and ended when it's removed: a GOAWAY, then the connection is let go
//! after `koyo_rpc::serve::ENDS_WITHIN`, which ends the calls it passed on to the daemons with it.
//! Each connection pings its peer once it's idle for the gateway's keepalive, and a peer that
//! doesn't answer within half of it is gone.

use std::convert::Infallible;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use koyo_gateway_control::DeviceId;
use koyo_pool_api::convert::refusal;
use koyo_pool_api::failure::{ErrorCode, Failure};
use koyo_pool_api::joining::JOIN_WITHIN;
use koyo_proto::pool::v1::pool_service_server::PoolServiceServer;
use koyo_rpc::serve::ENDS_WITHIN;
use koyo_rpc::tls::{self, Peer, PoolPeers};
use rustls::ServerConfig;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore, watch};
use tokio::task::JoinHandle;
use tonic::body::Body;
use tonic::service::Routes;
use tower::ServiceExt as _;

use super::proxy::Proxy;
use crate::gateway::Gateway;
use crate::served::pool::Served;

/// How many connections may be mid-handshake or a stranger's at once.
pub const HANDSHAKES: usize = 64;

/// How long the front door waits to take callers again when the system gave it none, as when the
/// process is out of descriptors.
const STARVED_WAIT: Duration = Duration::from_secs(1);

/// The front door on one place: its listeners, served on the gRPC runtime until stopped.
pub struct Door {
    pub addresses: Vec<SocketAddr>,
    accepting: Vec<JoinHandle<()>>,
}

impl Door {
    /// Serves `listeners`, of the network's place.
    pub fn start(
        gateway: &Arc<Gateway>,
        listeners: Vec<std::net::TcpListener>,
    ) -> io::Result<Door> {
        let runtime = koyo_rpc::runtime()?;
        let _entered = runtime.enter();
        let removed = Arc::downgrade(gateway);
        let peers = PoolPeers::new(move |key| {
            (removed.upgrade())
                .is_some_and(|gateway| gateway.is_removed(&DeviceId::from_bytes(*key)))
        });
        let config = Arc::new(tls::server_config(&gateway.identity, peers)?);
        let places = Arc::new(Semaphore::new(HANDSHAKES));
        let mut addresses = Vec::with_capacity(listeners.len());
        let mut accepting = Vec::with_capacity(listeners.len());
        for listener in listeners {
            listener.set_nonblocking(true)?;
            addresses.push(listener.local_addr()?);
            let listener = TcpListener::from_std(listener)?;
            let taking = accept(
                Arc::clone(gateway),
                listener,
                Arc::clone(&config),
                Arc::clone(&places),
            );
            accepting.push(runtime.spawn(taking));
        }
        Ok(Door {
            addresses,
            accepting,
        })
    }

    /// Stops listening. The connections taken go on.
    pub fn stop(self) {
        for accepting in self.accepting {
            accepting.abort();
        }
    }
}

/// Takes every caller `listener` hears that the network admits, each answered on a task of its
/// own while there's a place among the [`HANDSHAKES`] for it.
async fn accept(
    gateway: Arc<Gateway>,
    listener: TcpListener,
    config: Arc<ServerConfig>,
    places: Arc<Semaphore>,
) {
    loop {
        let (tcp, source) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(error) => {
                log::warn!("taking a caller failed: {error}; trying again in {STARVED_WAIT:?}");
                tokio::time::sleep(STARVED_WAIT).await;
                continue;
            }
        };
        if !gateway.admits(source.ip()) {
            log::info!("dropped a caller from {source}, which isn't on the network");
            continue;
        }
        let Ok(place) = Arc::clone(&places).try_acquire_owned() else {
            log::debug!("dropped a caller from {source}: {HANDSHAKES} are in their handshake");
            continue;
        };
        tokio::spawn(answer(
            Arc::clone(&gateway),
            (tcp, source),
            Arc::clone(&config),
            place,
        ));
    }
}

/// Who called, once the handshake is done.
enum Caller {
    /// A member, its connection kept under this number.
    Member(u64),
    /// Not a member: its place among the [`HANDSHAKES`] is held until its connection ends.
    Stranger { _place: OwnedSemaphorePermit },
}

/// The handshake with the caller on `tcp`, from `source`, then its connection served until it
/// ends.
async fn answer(
    gateway: Arc<Gateway>,
    (tcp, source): (TcpStream, SocketAddr),
    config: Arc<ServerConfig>,
    place: OwnedSemaphorePermit,
) {
    let inbound = match tls::accept(tcp, &config).await {
        Ok(inbound) => inbound,
        Err(error) => return log::debug!("a caller from {source} ended in its handshake: {error}"),
    };
    let (stream, peer) = inbound.into_parts();
    let device = DeviceId::from_bytes(peer.key);
    let cut = Arc::new(Notify::new());
    let who = match gateway.enlist(device, &cut) {
        Some(id) => {
            drop(place);
            Caller::Member(id)
        }
        None => Caller::Stranger { _place: place },
    };
    let (ending, ended) = watch::channel(());
    let door = Doorway {
        routes: routes(&gateway, (peer, source), &who, &cut),
        proxy: matches!(who, Caller::Member(_)).then(|| Proxy::new(&gateway, device, ended)),
    };
    let deadline = match &who {
        Caller::Member(_) => None,
        Caller::Stranger { .. } => Some(JOIN_WITHIN),
    };
    serve(&gateway, TokioIo::new(stream), door, (&cut, deadline)).await;
    drop(ending);
    if let Caller::Member(id) = who {
        gateway.unlist(device, id);
    }
}

/// What the gateway serves in its own process on a connection: `koyo.pool.v1`, for the peer the
/// handshake proved, and the standard health service.
fn routes(
    gateway: &Arc<Gateway>,
    (peer, source): (Peer, SocketAddr),
    who: &Caller,
    cut: &Arc<Notify>,
) -> Routes {
    let served = Served {
        gateway: Arc::clone(gateway),
        peer,
        source: source.ip(),
        member: matches!(who, Caller::Member(_)),
        ends: Arc::clone(cut),
    };
    let (_reporter, health) = tonic_health::server::health_reporter();
    Routes::new(PoolServiceServer::new(served))
        .add_service(health)
        .prepare()
}

/// Serves `io` as HTTP/2 with `door` until it ends, or until `cut` or `deadline` ends it: a
/// GOAWAY, then the connection is let go after [`ENDS_WITHIN`].
async fn serve(
    gateway: &Gateway,
    io: TokioIo<impl AsyncRead + AsyncWrite + Send + Unpin + 'static>,
    door: Doorway,
    (cut, deadline): (&Notify, Option<Duration>),
) {
    let keepalive = gateway.config.keepalive;
    let mut builder = hyper::server::conn::http2::Builder::new(TokioExecutor::new());
    builder
        .timer(TokioTimer::new())
        .keep_alive_interval(keepalive)
        .keep_alive_timeout(keepalive / 2)
        .max_concurrent_streams(None);
    let service = service_fn(move |request| door.clone().pass(request));
    let connection = builder.serve_connection(io, service);
    tokio::pin!(connection);
    let lasting = async {
        match deadline {
            Some(deadline) => tokio::time::sleep(deadline).await,
            None => std::future::pending().await,
        }
    };
    tokio::select! {
        served = connection.as_mut() => {
            if let Err(error) = served {
                log::debug!("a connection to the front door ended: {error}");
            }
            return;
        }
        () = cut.notified() => {}
        () = lasting => {}
    }
    connection.as_mut().graceful_shutdown();
    if tokio::time::timeout(ENDS_WITHIN, connection).await.is_err() {
        log::debug!("let a connection go {ENDS_WITHIN:?} after its GOAWAY");
    }
}

/// What a connection's calls are passed to: the gateway's own services, or a member's calls of
/// another package to its daemon.
#[derive(Clone)]
struct Doorway {
    routes: Routes,
    /// A member's; a stranger has none.
    proxy: Option<Proxy>,
}

impl Doorway {
    /// The answer to `request`: from the gateway itself for `koyo.pool.v1` and health; from the
    /// daemon of its package, passed on, for a member's; else refused.
    async fn pass(self, request: Request<Incoming>) -> Result<Response<Body>, Infallible> {
        let package = package(request.uri().path()).to_owned();
        if package == "koyo.pool.v1" || package == "grpc.health.v1" {
            return self.routes.oneshot(request).await;
        }
        if let Some(proxy) = &self.proxy {
            return Ok(proxy.pass(&package, request).await);
        }
        let failure = Failure::new(
            ErrorCode::NotInPool,
            "This device isn't in the pool: it may only join.",
        );
        Ok(refusal(&failure).into_http())
    }
}

/// The package a call's path names, as `koyo.term.v1` of `/koyo.term.v1.TermService/Watch`.
fn package(path: &str) -> &str {
    let service = path
        .trim_start_matches('/')
        .split('/')
        .next()
        .unwrap_or_default();
    service
        .rsplit_once('.')
        .map_or(service, |(package, _)| package)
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
