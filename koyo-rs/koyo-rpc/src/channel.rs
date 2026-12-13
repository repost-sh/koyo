//! A channel to a service, which every generated client is made on ([`on`]): over one pipe,
//! a connection to the service's socket on this machine or to another machine's, as whoever
//! opened it hands it over. The channel lasts as long as that connection and never connects
//! again; reaching the service again is opening another pipe and another channel.

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use hyper_util::rt::TokioIo;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tonic::transport::{Channel, Endpoint, Error};

use crate::serve::{KEEPALIVE, KEEPALIVE_TIMEOUT};

/// How long connecting may take.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// What a pipe to a service is, once whoever opened it is done with it: a stream to the
/// service, and what was read of it already, which comes first.
#[derive(Debug)]
pub struct Pipe {
    stream: Joined<std::os::unix::net::UnixStream, std::net::TcpStream>,
    read: Vec<u8>,
}

/// A local socket's connection or a TCP one: as its opener hands it over, and as the channel
/// reads and writes it on the runtime.
#[derive(Debug)]
enum Joined<U, T> {
    Unix(U),
    Tcp(T),
}

impl Pipe {
    /// The pipe, of which `read` was read already and comes first.
    #[must_use]
    pub fn with_read(mut self, read: Vec<u8>) -> Pipe {
        self.read = read;
        self
    }

    /// The pipe on the runtime it's made on.
    fn on_runtime(self) -> io::Result<PipeIo> {
        let stream = match self.stream {
            Joined::Unix(stream) => {
                stream.set_nonblocking(true)?;
                Joined::Unix(tokio::net::UnixStream::from_std(stream)?)
            }
            Joined::Tcp(stream) => {
                stream.set_nonblocking(true)?;
                stream.set_nodelay(true)?;
                Joined::Tcp(tokio::net::TcpStream::from_std(stream)?)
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

/// A pipe as the channel reads and writes it.
struct PipeIo {
    stream: Joined<tokio::net::UnixStream, tokio::net::TcpStream>,
    read: Vec<u8>,
    at: usize,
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
            Joined::Unix(stream) => Pin::new(stream).poll_read(cx, buf),
            Joined::Tcp(stream) => Pin::new(stream).poll_read(cx, buf),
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
            Joined::Unix(stream) => Pin::new(stream).poll_write(cx, buf),
            Joined::Tcp(stream) => Pin::new(stream).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match &mut self.get_mut().stream {
            Joined::Unix(stream) => Pin::new(stream).poll_flush(cx),
            Joined::Tcp(stream) => Pin::new(stream).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match &mut self.get_mut().stream {
            Joined::Unix(stream) => Pin::new(stream).poll_shutdown(cx),
            Joined::Tcp(stream) => Pin::new(stream).poll_shutdown(cx),
        }
    }
}

/// How every channel is set: HTTP/2 keepalive, idle or not, and a bound on connecting.
fn endpoint() -> Endpoint {
    Endpoint::from_static("http://koyo.invalid")
        .http2_keep_alive_interval(KEEPALIVE)
        .keep_alive_timeout(KEEPALIVE_TIMEOUT)
        .keep_alive_while_idle(true)
        .connect_timeout(CONNECT_TIMEOUT)
}

/// A channel over `pipe`, connected now: once the pipe's connection ends, every call on it
/// fails, as nothing connects it again.
pub async fn on(pipe: impl Into<Pipe>) -> Result<Channel, Error> {
    let mut pipe = Some(pipe.into());
    endpoint()
        .connect_with_connector(tower::service_fn(move |_| {
            let pipe = pipe.take();
            async move {
                let pipe = pipe.ok_or_else(|| {
                    io::Error::new(io::ErrorKind::NotConnected, "the pipe's one connection ended")
                })?;
                Ok::<_, io::Error>(TokioIo::new(pipe.on_runtime()?))
            }
        }))
        .await
}
