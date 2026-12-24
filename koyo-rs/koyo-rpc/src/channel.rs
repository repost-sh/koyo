//! A channel to a service, which every generated client is made on ([`on`]): over one pipe,
//! a connection to the service's socket on this machine or to another machine's, as whoever
//! opened it hands it over, or a TLS connection to another device's gateway
//! ([`crate::tls::dial`]). The channel lasts as long as that connection and never connects
//! again, and says when the connection ended ([`Ended`]), as this end may have it do; reaching the
//! service again is opening another pipe and another channel. A connection whose other end is gone
//! without a word looks up until a keepalive goes unanswered, or, for one asked for a sign of life
//! each beat ([`crate::tls::dial_beating`]), until it was silent for a few of them ([`silence`]).
//! Whoever has a reason to doubt one sooner asks whether it still answers ([`answers`]).

use std::future::Future;
use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use hyper_util::rt::TokioIo;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::watch;
use tokio_rustls::client::TlsStream;
use tonic::transport::{Channel, Endpoint, Error};
use tonic_health::pb::HealthCheckRequest;
use tonic_health::pb::health_client::HealthClient;

use self::silence::Silence;
use crate::serve::{KEEPALIVE, KEEPALIVE_TIMEOUT};

pub mod silence;

/// How long connecting may take.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// What a pipe to a service is, once whoever opened it is done with it: a stream to the
/// service, and what was read of it already, which comes first.
#[derive(Debug)]
pub struct Pipe {
    stream: Joined,
    read: Vec<u8>,
}

/// A local socket's connection or a TCP one, as its opener hands it over.
#[derive(Debug)]
enum Joined {
    Unix(std::os::unix::net::UnixStream),
    Tcp(std::net::TcpStream),
}

impl Pipe {
    /// The pipe, of which `read` was read already and comes first.
    #[must_use]
    pub fn with_read(mut self, read: Vec<u8>) -> Pipe {
        self.read = read;
        self
    }

    /// The pipe on the runtime it's made on.
    pub(crate) fn on_runtime(self) -> io::Result<PipeIo> {
        let stream = match self.stream {
            Joined::Unix(stream) => {
                stream.set_nonblocking(true)?;
                Stream::Unix(tokio::net::UnixStream::from_std(stream)?)
            }
            Joined::Tcp(stream) => {
                stream.set_nonblocking(true)?;
                stream.set_nodelay(true)?;
                Stream::Tcp(tokio::net::TcpStream::from_std(stream)?)
            }
        };
        Ok(PipeIo {
            stream,
            read: self.read,
            at: 0,
        })
    }
}

impl From<std::os::unix::net::UnixStream> for Pipe {
    fn from(stream: std::os::unix::net::UnixStream) -> Self {
        Pipe {
            stream: Joined::Unix(stream),
            read: Vec::new(),
        }
    }
}

impl From<std::net::TcpStream> for Pipe {
    fn from(stream: std::net::TcpStream) -> Self {
        Pipe {
            stream: Joined::Tcp(stream),
            read: Vec::new(),
        }
    }
}

/// A pipe's stream on the runtime: a local socket's connection, a TCP one, or a device's TLS
/// connection to another device's gateway, whose handshake is done.
enum Stream {
    Unix(tokio::net::UnixStream),
    Tcp(tokio::net::TcpStream),
    Tls(Box<TlsStream<tokio::net::TcpStream>>),
}

/// A pipe as a channel or a server reads and writes it, what was read of it already first.
pub(crate) struct PipeIo {
    stream: Stream,
    read: Vec<u8>,
    at: usize,
}

impl PipeIo {
    /// A TLS connection to another device's gateway, whose handshake is done, of which `read` was
    /// read already and comes first.
    pub(crate) fn tls(stream: TlsStream<tokio::net::TcpStream>, read: Vec<u8>) -> PipeIo {
        PipeIo {
            stream: Stream::Tls(Box::new(stream)),
            read,
            at: 0,
        }
    }
}

impl AsyncRead for PipeIo {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let pipe = self.get_mut();
        if pipe.at < pipe.read.len() {
            let left = &pipe.read[pipe.at..];
            let n = left.len().min(buf.remaining());
            buf.put_slice(&left[..n]);
            pipe.at += n;
            return Poll::Ready(Ok(()));
        }
        match &mut pipe.stream {
            Stream::Unix(stream) => Pin::new(stream).poll_read(cx, buf),
            Stream::Tcp(stream) => Pin::new(stream).poll_read(cx, buf),
            Stream::Tls(stream) => Pin::new(stream.as_mut()).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for PipeIo {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match &mut self.get_mut().stream {
            Stream::Unix(stream) => Pin::new(stream).poll_write(cx, buf),
            Stream::Tcp(stream) => Pin::new(stream).poll_write(cx, buf),
            Stream::Tls(stream) => Pin::new(stream.as_mut()).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match &mut self.get_mut().stream {
            Stream::Unix(stream) => Pin::new(stream).poll_flush(cx),
            Stream::Tcp(stream) => Pin::new(stream).poll_flush(cx),
            Stream::Tls(stream) => Pin::new(stream.as_mut()).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match &mut self.get_mut().stream {
            Stream::Unix(stream) => Pin::new(stream).poll_shutdown(cx),
            Stream::Tcp(stream) => Pin::new(stream).poll_shutdown(cx),
            Stream::Tls(stream) => Pin::new(stream.as_mut()).poll_shutdown(cx),
        }
    }
}

/// How a channel's connection stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stands {
    Up,
    Ended,
    /// It ended as nothing was heard on it any more ([`Silence`]).
    Silent,
}

/// A channel's pipe, which says when its connection ended: once a read reaches its end or fails, or
/// it was silent for too long, it says so in `stands`, and as the channel lets go of the pipe,
/// `stands` closes. Once this end hangs up, all that's asked of it fails, whatever the connection's
/// other end or the network does.
struct Watched {
    pipe: PipeIo,
    stands: watch::Sender<Stands>,
    /// Told each time something is heard.
    heard: watch::Sender<()>,
    /// How long nothing was heard, on a connection asked for a sign of life each beat.
    silence: Option<Silence>,
    /// Comes as this end hangs up; none once it came.
    hanging_up: Option<Pin<Box<dyn Future<Output = ()> + Send>>>,
}

impl Watched {
    fn new(
        pipe: PipeIo,
        (stands, heard): (watch::Sender<Stands>, watch::Sender<()>),
        silence: Option<Silence>,
        mut hung_up: watch::Receiver<bool>,
    ) -> Self {
        Watched {
            pipe,
            stands,
            heard,
            silence,
            hanging_up: Some(Box::pin(async move {
                if hung_up.wait_for(|hung_up| *hung_up).await.is_err() {
                    std::future::pending::<()>().await;
                }
            })),
        }
    }

    /// The pipe, unless this end hung up; whoever polls it is woken when it does.
    fn held(&mut self, cx: &mut Context<'_>) -> io::Result<Pin<&mut PipeIo>> {
        let coming = self.hanging_up.as_mut();
        if coming.is_none_or(|coming| coming.as_mut().poll(cx).is_ready()) {
            self.hanging_up = None;
            self.stands.send_replace(Stands::Ended);
            return Err(io::Error::new(
                io::ErrorKind::ConnectionAborted,
                "this end hung up",
            ));
        }
        Ok(Pin::new(&mut self.pipe))
    }

    /// What a write or a flush came to, which tells whether the other end takes what's sent.
    fn wrote<T>(&mut self, polled: Poll<io::Result<T>>) -> Poll<io::Result<T>> {
        if let Some(silence) = &mut self.silence {
            silence.wrote(&polled);
        }
        polled
    }
}

impl AsyncRead for Watched {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let watched = self.get_mut();
        let (room, filled) = (buf.remaining(), buf.filled().len());
        let polled = watched.held(cx)?.poll_read(cx, buf);
        match &polled {
            Poll::Ready(Ok(())) if room == 0 || buf.filled().len() > filled => {
                watched.heard.send_replace(());
                if let Some(silence) = &mut watched.silence {
                    silence.broken();
                }
            }
            Poll::Ready(_) => {
                watched.stands.send_replace(Stands::Ended);
            }
            Poll::Pending => {
                let silence = watched.silence.as_mut();
                if silence.is_some_and(|silence| silence.lasted(cx)) {
                    watched.stands.send_replace(Stands::Silent);
                    return Poll::Ready(Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "nothing is heard on the connection",
                    )));
                }
            }
        }
        polled
    }
}

impl AsyncWrite for Watched {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let watched = self.get_mut();
        let polled = watched.held(cx)?.poll_write(cx, buf);
        watched.wrote(polled)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let watched = self.get_mut();
        let polled = watched.held(cx)?.poll_flush(cx);
        watched.wrote(polled)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.get_mut().held(cx)?.poll_shutdown(cx)
    }
}

/// HTTP/2 receive windows wide enough to deliver a full chat snapshot in one round trip instead
/// of stalling on 64 KiB flow-control updates over Wi-Fi or Tailscale.
const STREAM_WINDOW: u32 = 4 << 20;
const CONNECTION_WINDOW: u32 = 8 << 20;

/// How every channel is set: HTTP/2 keepalive, idle or not, wide receive windows, and a bound on
/// connecting.
fn endpoint() -> Endpoint {
    Endpoint::from_static("http://koyo.invalid")
        .http2_keep_alive_interval(KEEPALIVE)
        .keep_alive_timeout(KEEPALIVE_TIMEOUT)
        .keep_alive_while_idle(true)
        .initial_stream_window_size(Some(STREAM_WINDOW))
        .initial_connection_window_size(Some(CONNECTION_WINDOW))
        .connect_timeout(CONNECT_TIMEOUT)
}

/// How long HTTP/2 waits for a ping's answer on a connection asked each beat, where the silence tells
/// whether it's gone ([`silence`]): longer than any answer waits behind what a slow network carries.
const PONG_WITHIN: Duration = Duration::from_hours(1);

/// The end of a channel's one connection, which comes once: when its pipe reached its end or
/// failed, or was silent for too long, or the channel let go of it, as it does of a connection that
/// ended for any cause, a keepalive unanswered among them; or when this end hangs up
/// ([`Ended::hang_up`]). Its clones are the one end.
#[derive(Clone, Debug)]
pub struct Ended {
    stands: watch::Receiver<Stands>,
    heard: watch::Receiver<()>,
    hung_up: watch::Sender<bool>,
}

impl Ended {
    /// Whether the connection ended.
    #[must_use]
    pub fn is_ended(&self) -> bool {
        *self.hung_up.borrow()
            || *self.stands.borrow() != Stands::Up
            || self.stands.has_changed().is_err()
    }

    /// Whether it ended as nothing was heard on it any more: the network carries nothing, or the
    /// other end is gone.
    #[must_use]
    pub fn fell_silent(&self) -> bool {
        *self.stands.borrow() == Stands::Silent
    }

    /// Ends the connection from this end, now: every call on it fails, on every client made on its
    /// channel, though its other end is gone without a word.
    pub fn hang_up(&self) {
        self.hung_up.send_replace(true);
    }

    /// Whether `other` is the end of the same connection.
    #[must_use]
    pub fn is(&self, other: &Ended) -> bool {
        self.stands.same_channel(&other.stands)
    }

    /// Comes once the connection ended.
    pub async fn wait(mut self) {
        let _ended = self.stands.wait_for(|stands| *stands != Stands::Up).await;
    }

    /// Whether anything more is heard on the connection from now on, `within` so long.
    pub async fn hears(&self, within: Duration) -> bool {
        let mut heard = self.heard.clone();
        heard.mark_unchanged();
        matches!(
            tokio::time::timeout(within, heard.changed()).await,
            Ok(Ok(()))
        )
    }
}

/// Whether the server at the other end of `channel` answers on it `within` so long: it's asked for
/// its health, which every server of Koyo's says. Its answer waits its turn behind what the server is
/// sending already ([`Ended::hears`]).
pub async fn answers(channel: Channel, within: Duration) -> bool {
    let mut health = HealthClient::new(channel);
    let asked = health.check(HealthCheckRequest::default());
    matches!(tokio::time::timeout(within, asked).await, Ok(Ok(_)))
}

/// A channel over `pipe`, connected now, and its connection's end: once the pipe's connection
/// ends, every call on it fails, as nothing connects it again.
pub async fn on(pipe: impl Into<Pipe>) -> Result<(Channel, Ended), Error> {
    let pipe = pipe.into();
    over(None, move || pipe.on_runtime()).await
}

/// A channel over `pipe`, a connection to a gateway's hosts socket, on which every call goes to
/// the host of the pool whose key is `key`: each call names it in its `:authority`, the key in
/// hex, and the gateway passes it on over its own connection to that host. The same generated
/// client runs on it as on a service's socket here; the key never leaves the gateway. The channel
/// lasts as long as its connection to the gateway, as [`on`]'s does, whatever becomes of the
/// gateway's connection to the host, whose end a call answers as the gateway says.
pub async fn to_host(pipe: impl Into<Pipe>, key: &[u8; 32]) -> Result<(Channel, Ended), Error> {
    let pipe = pipe.into();
    let host = Endpoint::from_shared(format!("http://{}", crate::tls::hex(key)))?;
    let endpoint = endpoint().origin(host.uri().clone());
    over_at(endpoint, None, move || pipe.on_runtime()).await
}

/// A channel over the one pipe `open` makes on the runtime, connected now, and its connection's
/// end, as [`on`] makes one.
///
/// With a `beat`, the other end is asked for a sign of life each one nothing is heard for: silent for
/// [`silence::BEATS`] of them, the connection ended.
pub(crate) async fn over(
    beat: Option<Duration>,
    open: impl FnOnce() -> io::Result<PipeIo> + Send + 'static,
) -> Result<(Channel, Ended), Error> {
    let endpoint = match beat {
        Some(beat) => (endpoint().http2_keep_alive_interval(beat)).keep_alive_timeout(PONG_WITHIN),
        None => endpoint(),
    };
    over_at(endpoint, beat, open).await
}

/// A channel set as `endpoint` says over the one pipe `open` makes on the runtime, connected now,
/// and its connection's end; its silence counted in beats of `beat`, if it's asked each.
async fn over_at(
    endpoint: Endpoint,
    beat: Option<Duration>,
    open: impl FnOnce() -> io::Result<PipeIo> + Send + 'static,
) -> Result<(Channel, Ended), Error> {
    let (ending, stands) = watch::channel(Stands::Up);
    let (hearing, heard) = watch::channel(());
    let (hung_up, hanging_up) = watch::channel(false);
    let mut pipe = Some((open, (ending, hearing), hanging_up));
    let channel = endpoint
        .connect_with_connector(tower::service_fn(move |_| {
            let pipe = pipe.take();
            async move {
                let (open, telling, hanging_up) = pipe.ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::NotConnected,
                        "the pipe's one connection ended",
                    )
                })?;
                let silence = beat.map(Silence::new);
                let watched = Watched::new(open()?, telling, silence, hanging_up);
                Ok::<_, io::Error>(TokioIo::new(watched))
            }
        }))
        .await?;
    let ended = Ended {
        stands,
        heard,
        hung_up,
    };
    Ok((channel, ended))
}

#[cfg(test)]
mod tests;
