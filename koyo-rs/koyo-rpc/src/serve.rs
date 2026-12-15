//! A daemon's server. The daemon keeps its own accept loops, which check who connected and stop
//! with it, and hands each connection it takes to the server with the listener it came on
//! ([`Accepted::hand`]), or has every connection a listener takes handed so
//! ([`Accepted::hand_every`]). The server serves each connection with services made for the
//! listener it came on ([`serve`]), so a service holds who its calls are from as it's made, and
//! never looks it up ([`crate::Caller::of`]). Which listeners there are is each server's own: a
//! daemon's are its socket, the gateway's and a container's door ([`Origin`]); the app's include
//! pipes it dialed itself, each for whoever asked for it. A connection is handed as a pipe, so
//! one whose first bytes its holder read already is served from them on; a front door's TLS
//! connection is handed with the peer its handshake proved, which each request on it carries
//! among its extensions ([`Accepted::hand_inbound`], [`crate::tls::Peer`]). A daemon holds its
//! server as a [`Server`], which it stops as it stops; a test's stand-in is handed a connection
//! as one a listener took ([`Accepted::connect`]).

use std::future::Future;
use std::io;
use std::pin::pin;
use std::task::{Context, Poll};
use std::time::Duration;

use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto::Builder;
use hyper_util::server::graceful::GracefulShutdown;
use hyper_util::service::TowerToHyperService;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio_rustls::TlsStream;
use tonic::codegen::http;
use tonic::service::Routes;

use crate::channel::{Pipe, PipeIo};
use crate::runtime::runtime;
use crate::tls::{Inbound, Peer};

/// How often an idle connection is pinged, and how long the ping's answer may take before the
/// connection is taken for gone: HTTP/2's own keepalive, the same at both ends.
pub const KEEPALIVE: Duration = Duration::from_secs(20);
pub const KEEPALIVE_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a stopping daemon waits for its connections to end once their calls are done.
pub const ENDS_WITHIN: Duration = Duration::from_secs(2);

/// Which of a daemon's listeners a connection came on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The service's own socket, which only this machine's user reaches.
    Here,
    /// The socket the gateway passes calls from elsewhere to, each naming its caller.
    Forwarded,
    /// The door of the container named, whose processes reach the service through it.
    Door(String),
}

/// A connection the server was handed, and the listener it came on, of the server's own
/// listeners `O`; and for a front door's, the peer its handshake proved.
struct Conn<O> {
    io: PipeIo,
    origin: O,
    peer: Option<Peer>,
}

/// The daemon's half: what its accept loops hand connections to.
#[derive(Debug)]
pub struct Accepted<O> {
    tx: mpsc::UnboundedSender<Conn<O>>,
}

impl<O> Clone for Accepted<O> {
    fn clone(&self) -> Self {
        Accepted {
            tx: self.tx.clone(),
        }
    }
}

/// The server's half: the connections handed over, in turn.
pub struct Incoming<O> {
    conns: mpsc::UnboundedReceiver<Conn<O>>,
}

/// A pair through which a daemon's accept loops reach its server, whose listeners are `O`.
pub fn accepted<O>() -> (Accepted<O>, Incoming<O>) {
    let (tx, conns) = mpsc::unbounded_channel();
    (Accepted { tx }, Incoming { conns })
}

impl<O> Accepted<O> {
    /// Hands `pipe`, which came on the listener `origin` names, to the server, which serves it
    /// from what was read of it already on.
    pub fn hand(&self, pipe: impl Into<Pipe>, origin: O) -> io::Result<()> {
        let _entered = runtime()?.enter();
        let io = pipe.into().on_runtime()?;
        self.send(Conn {
            io,
            origin,
            peer: None,
        })
    }

    /// Hands `inbound`, a TLS connection a front door took on the listener `origin` names, to
    /// the server, which hands the peer it proved to every request on it.
    pub fn hand_inbound(&self, inbound: Inbound, origin: O) -> io::Result<()> {
        let (stream, peer) = inbound.into_parts();
        self.send(Conn {
            io: PipeIo::tls(TlsStream::Server(stream), Vec::new()),
            origin,
            peer: Some(peer),
        })
    }

    fn send(&self, conn: Conn<O>) -> io::Result<()> {
        self.tx
            .send(conn)
            .map_err(|_gone| io::Error::new(io::ErrorKind::BrokenPipe, "the server stopped"))
    }

    /// A connection to the server, as one the listener `origin` names took: the other end of
    /// what's handed over, as a test's stand-in is reached.
    pub fn connect(&self, origin: O) -> io::Result<std::os::unix::net::UnixStream> {
        let (ours, theirs) = std::os::unix::net::UnixStream::pair()?;
        self.hand(theirs, origin)?;
        Ok(ours)
    }

    /// Hands every connection `listener` takes to the server, as having come on the listener
    /// `origin` names, until the listener fails or the server stopped: what ended it. It
    /// blocks all along, on the thread it's called on.
    pub fn hand_every(&self, listener: &std::os::unix::net::UnixListener, origin: &O) -> io::Error
    where
        O: Clone,
    {
        loop {
            let handed = listener
                .accept()
                .and_then(|(stream, _)| self.hand(stream, origin.clone()));
            if let Err(error) = handed {
                return error;
            }
        }
    }
}

/// Serves each connection handed over through `incoming` with the services `routes` makes for
/// the listener it came on, and the standard health service, which says it serves; until `stop`
/// comes, or nothing is left to hand it a connection (every [`Accepted`] dropped). Then it takes
/// no more, ends each connection once the calls on it are done, and returns when every one
/// ended. Each connection is HTTP/2 alone, with its keepalive both ways
/// ([`KEEPALIVE`]), so a peer gone is seen without a beat of Koyo's own, and as many calls and
/// streams at once as its client makes: a client holds a stream for each terminal it shows and
/// each thing it follows, on its one connection.
pub async fn serve<O>(
    incoming: Incoming<O>,
    routes: impl Fn(&O) -> Routes,
    stop: impl Future<Output = ()>,
) {
    let (_reporter, health) = tonic_health::server::health_reporter();
    let mut builder = Builder::new(TokioExecutor::new()).http2_only();
    builder
        .http2()
        .timer(TokioTimer::new())
        .keep_alive_interval(KEEPALIVE)
        .keep_alive_timeout(KEEPALIVE_TIMEOUT)
        .max_concurrent_streams(None);
    let graceful = GracefulShutdown::new();
    let Incoming { mut conns } = incoming;
    let mut stop = pin!(stop);
    loop {
        let conn = tokio::select! {
            () = &mut stop => break,
            conn = conns.recv() => conn,
        };
        let Some(conn) = conn else {
            break;
        };
        let served = Peered {
            routes: routes(&conn.origin).add_service(health.clone()).prepare(),
            peer: conn.peer,
        };
        let connection = builder
            .serve_connection(TokioIo::new(conn.io), TowerToHyperService::new(served))
            .into_owned();
        let watched = graceful.watch(connection);
        tokio::spawn(async move {
            if let Err(error) = watched.await {
                log::debug!("a connection ended with an error: {error}");
            }
        });
    }
    drop(conns);
    graceful.shutdown().await;
}

/// A connection's services, which hand each request the peer the connection's handshake
/// proved, when it was a front door's.
#[derive(Clone)]
struct Peered {
    routes: Routes,
    peer: Option<Peer>,
}

impl<B> tower::Service<http::Request<B>> for Peered
where
    Routes: tower::Service<http::Request<B>>,
{
    type Response = <Routes as tower::Service<http::Request<B>>>::Response;
    type Error = <Routes as tower::Service<http::Request<B>>>::Error;
    type Future = <Routes as tower::Service<http::Request<B>>>::Future;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.routes.poll_ready(cx)
    }

    fn call(&mut self, mut request: http::Request<B>) -> Self::Future {
        if let Some(peer) = self.peer {
            request.extensions_mut().insert(peer);
        }
        self.routes.call(request)
    }
}

/// A server of what `routes` makes for each connection, as [`serve`] serves it, serving on the
/// process's gRPC runtime for as long as the process lasts, as a test's stand-in serves: what
/// it's handed connections through.
pub fn standing<O: Send + 'static>(
    routes: impl Fn(&O) -> Routes + Send + 'static,
) -> io::Result<Accepted<O>> {
    let (accepted, incoming) = accepted();
    runtime()?.spawn(serve(incoming, routes, std::future::pending()));
    Ok(accepted)
}

/// A daemon's server, serving on the process's gRPC runtime what its accept loops hand it
/// ([`Server::accepted`]) until it's stopped, or dropped.
#[derive(Debug)]
pub struct Server<O> {
    accepted: Accepted<O>,
    stop: oneshot::Sender<()>,
    serving: JoinHandle<()>,
}

impl<O: Send + 'static> Server<O> {
    /// A server of what `routes` makes for each connection, as [`serve`] serves it, serving now.
    pub fn start(routes: impl Fn(&O) -> Routes + Send + 'static) -> io::Result<Server<O>> {
        let (accepted, incoming) = accepted();
        let (stop, stopped) = oneshot::channel::<()>();
        let stopping = async {
            let _ = stopped.await;
        };
        let serving = runtime()?.spawn(serve(incoming, routes, stopping));
        Ok(Server {
            accepted,
            stop,
            serving,
        })
    }

    /// What its accept loops hand connections to.
    pub fn accepted(&self) -> &Accepted<O> {
        &self.accepted
    }

    /// Stops it: it takes no more connections, and ends each it serves once the calls on it are
    /// done, waiting `within` at most for them all, after which it's left to end as it does. It
    /// blocks all along, on the thread it's called on.
    pub fn stop_within(self, within: Duration) {
        let _ = self.stop.send(());
        let ended = runtime().map(|runtime| {
            runtime.block_on(async { tokio::time::timeout(within, self.serving).await })
        });
        match ended {
            Ok(Ok(Ok(()))) => {}
            Ok(Ok(Err(error))) => log::warn!("the server's task ended: {error}"),
            Ok(Err(_late)) => log::warn!("stopping with connections still open"),
            Err(error) => log::warn!("couldn't wait for the server to end: {error}"),
        }
    }
}
