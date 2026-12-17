//! A channel to a service, which every generated client is made on ([`on`]): over one pipe,
//! a connection to the service's socket on this machine or to another machine's, as whoever
//! opened it hands it over, or a TLS connection to another device's gateway
//! ([`crate::tls::dial`]). The channel lasts as long as that connection and never connects
//! again, and says when the connection ended ([`Ended`]); reaching the service again is opening
//! another pipe and another channel.

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use hyper_util::rt::TokioIo;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::watch;
use tokio_rustls::client::TlsStream;
use tonic::transport::{Channel, Endpoint, Error};

use crate::serve::{KEEPALIVE, KEEPALIVE_TIMEOUT};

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

/// A channel's pipe, which says when its connection ended: once a read reaches its end or fails
/// it sets `ended`, and as the channel lets go of the pipe, `ended` closes.
struct Watched {
    pipe: PipeIo,
    ended: watch::Sender<bool>,
}

impl AsyncRead for Watched {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let watched = self.get_mut();
        let (room, filled) = (buf.remaining(), buf.filled().len());
        let polled = Pin::new(&mut watched.pipe).poll_read(cx, buf);
        let at_end = match &polled {
            Poll::Ready(Ok(())) => room > 0 && buf.filled().len() == filled,
            Poll::Ready(Err(_)) => true,
            Poll::Pending => false,
        };
        if at_end {
            watched.ended.send_replace(true);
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
        Pin::new(&mut self.get_mut().pipe).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().pipe).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().pipe).poll_shutdown(cx)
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

/// The end of a channel's one connection, which comes once: when its pipe reached its end or
/// failed, or the channel let go of it, as it does of a connection that ended for any cause, a
/// keepalive unanswered among them.
#[derive(Clone, Debug)]
pub struct Ended {
    ended: watch::Receiver<bool>,
}

impl Ended {
    /// Whether the connection ended.
    #[must_use]
    pub fn is_ended(&self) -> bool {
        *self.ended.borrow() || self.ended.has_changed().is_err()
    }

    /// Comes once the connection ended.
    pub async fn wait(mut self) {
        let _ended = self.ended.wait_for(|ended| *ended).await;
    }
}

/// A channel over `pipe`, connected now, and its connection's end: once the pipe's connection
/// ends, every call on it fails, as nothing connects it again.
pub async fn on(pipe: impl Into<Pipe>) -> Result<(Channel, Ended), Error> {
    let pipe = pipe.into();
    over(move || pipe.on_runtime()).await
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
    over_at(endpoint, move || pipe.on_runtime()).await
}

/// A channel over the one pipe `open` makes on the runtime, connected now, and its connection's
/// end, as [`on`] makes one.
pub(crate) async fn over(
    open: impl FnOnce() -> io::Result<PipeIo> + Send + 'static,
) -> Result<(Channel, Ended), Error> {
    over_at(endpoint(), open).await
}

/// A channel set as `endpoint` says over the one pipe `open` makes on the runtime, connected now,
/// and its connection's end.
async fn over_at(
    endpoint: Endpoint,
    open: impl FnOnce() -> io::Result<PipeIo> + Send + 'static,
) -> Result<(Channel, Ended), Error> {
    let (ending, ended) = watch::channel(false);
    let mut pipe = Some((open, ending));
    let channel = endpoint
        .connect_with_connector(tower::service_fn(move |_| {
            let pipe = pipe.take();
            async move {
                let (open, ending) = pipe.ok_or_else(|| {
                    io::Error::new(io::ErrorKind::NotConnected, "the pipe's one connection ended")
                })?;
                Ok::<_, io::Error>(TokioIo::new(Watched {
                    pipe: open()?,
                    ended: ending,
                }))
            }
        }))
        .await?;
    Ok((channel, Ended { ended }))
}
