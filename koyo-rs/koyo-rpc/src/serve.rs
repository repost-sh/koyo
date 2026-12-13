//! A daemon's server. The daemon keeps its own accept loops, which check who connected and stop
//! with it, and hands each connection it takes to the server tagged with the listener it came on
//! ([`Accepted::hand`]), or has every connection a listener takes handed so
//! ([`Accepted::hand_every`]); the server serves them all, and [`crate::Caller::of`] reads the
//! tag.

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use futures::Stream;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::UnixStream;
use tokio::sync::mpsc;
use tokio_stream::wrappers::UnboundedReceiverStream;
use tonic::transport::Server;
use tonic::transport::server::{Connected, Router};

use crate::runtime::runtime;

/// How often an idle connection is pinged, and how long the ping's answer may take before the
/// connection is taken for gone: HTTP/2's own keepalive, the same at both ends.
pub const KEEPALIVE: Duration = Duration::from_secs(20);
pub const KEEPALIVE_TIMEOUT: Duration = Duration::from_secs(10);

/// Which of a service's listeners a connection came on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The service's own socket, which only this machine's user reaches.
    Here,
    /// The socket the gateway passes calls from elsewhere to, each naming its caller.
    Forwarded,
    /// The door of the container named, whose processes reach the service through it.
    Door(String),
}

/// A connection the daemon took, as the server serves it.
pub struct Conn {
    io: UnixStream,
    origin: Origin,
}

impl Connected for Conn {
    type ConnectInfo = Origin;

    fn connect_info(&self) -> Origin {
        self.origin.clone()
    }
}

impl AsyncRead for Conn {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().io).poll_read(cx, buf)
    }
}

impl AsyncWrite for Conn {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().io).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().io).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().io).poll_shutdown(cx)
    }
}

/// The daemon's half: what its accept loops hand connections to.
#[derive(Clone, Debug)]
pub struct Accepted {
    tx: mpsc::UnboundedSender<Conn>,
}

/// The server's half: the connections handed over, in turn.
pub struct Incoming {
    conns: UnboundedReceiverStream<Conn>,
}

/// A pair through which a daemon's accept loops reach its server.
pub fn accepted() -> (Accepted, Incoming) {
    let (tx, rx) = mpsc::unbounded_channel();
    let conns = UnboundedReceiverStream::new(rx);
    (Accepted { tx }, Incoming { conns })
}

impl Accepted {
    /// Hands `stream`, which came on the listener `origin` names, to the server.
    pub fn hand(&self, stream: std::os::unix::net::UnixStream, origin: Origin) -> io::Result<()> {
        stream.set_nonblocking(true)?;
        let _entered = runtime()?.enter();
        let io = UnixStream::from_std(stream)?;
        self.tx
            .send(Conn { io, origin })
            .map_err(|_gone| io::Error::new(io::ErrorKind::BrokenPipe, "the server stopped"))
    }

    /// Hands every connection `listener` takes to the server, as having come on the listener
    /// `origin` names, until the listener fails or the server stopped: what ended it. It
    /// blocks all along, on the thread it's called on.
    pub fn hand_every(
        &self,
        listener: &std::os::unix::net::UnixListener,
        origin: &Origin,
    ) -> io::Error {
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

impl Stream for Incoming {
    type Item = io::Result<Conn>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Pin::new(&mut self.get_mut().conns)
            .poll_next(cx)
            .map(|conn| conn.map(Ok))
    }
}

/// A server as every daemon's is set: HTTP/2 keepalive both ways, so a peer gone is seen
/// without a beat of Koyo's own, and the standard health service, which says it serves.
pub fn server() -> Router {
    let (_reporter, health) = tonic_health::server::health_reporter();
    Server::builder()
        .http2_keepalive_interval(Some(KEEPALIVE))
        .http2_keepalive_timeout(Some(KEEPALIVE_TIMEOUT))
        .add_service(health)
}
