//! A connection to the daemon, as the app, the command line and the tests use it: one
//! reader thread demultiplexes what arrives, answers go back to whoever asked, and
//! everything else (output, snapshots, events) lands in an inbox channel the caller drains.
//! It's made over a stream already connected to the daemon, however it was reached: the
//! own daemon's socket, a host's through the gateway, or a phone's TCP connection to a host
//! (`koyo_frame::Stream`). What callers send goes through one writing thread, so none waits
//! on a slow link (`writer`).

use std::collections::HashMap;
use std::io::{self, Read as _, Write as _};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, bounded};
use koyo_frame::{Behind, Stream};
use parking_lot::Mutex;

use crate::framing::{Decoder, FrameError, Input, Paste};
use crate::message::Message;
use crate::protocol::{
    HANDSHAKE_LIMIT, Hello, Outcome, ProtocolError, Request, RequestBody, Response, ResponseBody,
    Welcome,
};
use writer::Writer;

mod writer;

/// How long a request may take before the caller gives up on it.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a write may wait on a peer that takes none of it before the connection ends. A
/// write the peer took part of before it stopped reading waits once more, so a peer that
/// stops ends the connection within twice this.
pub const WRITE_LIMIT: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub enum ClientError {
    Io(io::Error),
    Frame(FrameError),
    /// The daemon answered with an error.
    Protocol(ProtocolError),
    /// The connection ended before the answer came.
    Closed,
    Timeout,
    /// Nothing connected: the daemon couldn't be reached.
    Offline(io::Error),
    /// The daemon speaks another protocol, and one side is behind.
    Behind(Behind),
    /// The app's own daemon is another build's, which it replaces (`OwnDaemon`).
    OtherBuild(String),
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClientError::Io(error) => write!(f, "{error}"),
            ClientError::Frame(error) => write!(f, "{error}"),
            ClientError::Protocol(error) => write!(f, "{}", error.message),
            ClientError::Closed => f.write_str("the daemon closed the connection"),
            ClientError::Timeout => f.write_str("the daemon didn't answer in time"),
            ClientError::Offline(error) => write!(f, "the terminals can't be reached: {error}"),
            ClientError::Behind(behind) => write!(f, "{behind}"),
            ClientError::OtherBuild(which) => f.write_str(which),
        }
    }
}

impl std::error::Error for ClientError {}

impl From<io::Error> for ClientError {
    fn from(error: io::Error) -> Self {
        ClientError::Io(error)
    }
}

impl From<FrameError> for ClientError {
    fn from(error: FrameError) -> Self {
        ClientError::Frame(error)
    }
}

impl From<ProtocolError> for ClientError {
    fn from(error: ProtocolError) -> Self {
        ClientError::Protocol(error)
    }
}

/// A live connection; cloneable through its `Arc`, usable from any thread.
pub struct Connection {
    writer: Writer,
    /// The stream, to end it from here.
    stream: Box<dyn Stream>,
    next_req: AtomicU32,
    pending: Mutex<HashMap<u32, Sender<Response>>>,
    closed: AtomicBool,
}

impl Connection {
    /// Says hello over `stream`, connected to the daemon, and starts the reader thread, which
    /// sends every frame that isn't an answer to `inbox`, and drops them once its receiver
    /// is gone; answers come either way. A daemon of another protocol refuses the hello, and
    /// says which side is behind. Either side's half of the handshake may take
    /// `HANDSHAKE_LIMIT`.
    pub fn over(
        stream: impl Stream,
        hello: &Hello,
        inbox: Sender<Message>,
    ) -> Result<(Arc<Connection>, Welcome), ClientError> {
        Connection::over_read(stream, &[], hello, inbox)
    }

    /// As [`Connection::over`], over a stream of which `read` was read already and comes
    /// first: a pipe to the daemon through a container's door, whose first bytes may have come
    /// with the answer that made it one.
    pub fn over_read(
        stream: impl Stream,
        read: &[u8],
        hello: &Hello,
        inbox: Sender<Message>,
    ) -> Result<(Arc<Connection>, Welcome), ClientError> {
        let mut stream: Box<dyn Stream> = Box::new(stream);
        let mut out = Vec::new();
        Message::Hello(hello.clone()).encode(&mut out)?;
        stream.set_write_timeout(Some(HANDSHAKE_LIMIT))?;
        stream.write_all(&out)?;
        stream.set_read_timeout(Some(HANDSHAKE_LIMIT))?;
        let mut decoder = Decoder::new();
        decoder.feed(read);
        let mut buf = vec![0u8; 64 * 1024];
        let welcome = loop {
            let Some(frame) = decoder.next_frame()? else {
                let n = stream.read(&mut buf)?;
                if n == 0 {
                    return Err(ClientError::Closed);
                }
                decoder.feed(&buf[..n]);
                continue;
            };
            match Message::decode(frame)? {
                Message::Welcome(welcome) => break welcome,
                Message::Response(Response {
                    outcome: Outcome::Err(error),
                    ..
                }) => {
                    return Err(match error.behind(&hello.speaks()) {
                        Some(behind) => ClientError::Behind(behind),
                        None => error.into(),
                    });
                }
                other => {
                    return Err(ClientError::Frame(FrameError::Codec {
                        kind: other.kind(),
                        detail: "expected a welcome".into(),
                    }));
                }
            }
        };
        stream.set_read_timeout(None)?;
        let reader = stream.try_clone()?;
        let connection = Arc::new(Connection {
            writer: Writer::start(stream.try_clone()?)?,
            stream,
            next_req: AtomicU32::new(1),
            pending: Mutex::default(),
            closed: AtomicBool::new(false),
        });
        let for_reader = Arc::clone(&connection);
        std::thread::Builder::new()
            .name("term-client-read".into())
            .spawn(move || for_reader.read_loop(reader, decoder, &inbox))?;
        Ok((connection, welcome))
    }

    /// Sends a request and waits for its answer.
    pub fn request(&self, body: RequestBody) -> Result<ResponseBody, ClientError> {
        let req = self.next_req.fetch_add(1, Ordering::AcqRel);
        let (tx, rx) = bounded(1);
        self.pending.lock().insert(req, tx);
        if let Err(error) = self.send(&Message::Request(Request { req, body })) {
            self.pending.lock().remove(&req);
            return Err(error);
        }
        match rx.recv_timeout(REQUEST_TIMEOUT) {
            Ok(Response {
                outcome: Outcome::Ok(body),
                ..
            }) => Ok(body),
            Ok(Response {
                outcome: Outcome::Err(error),
                ..
            }) => Err(error.into()),
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                self.pending.lock().remove(&req);
                Err(ClientError::Timeout)
            }
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => Err(ClientError::Closed),
        }
    }

    /// Queues one message.
    pub fn send(&self, message: &Message) -> Result<(), ClientError> {
        let mut out = Vec::new();
        message.encode(&mut out)?;
        self.writer.send(out)
    }

    /// Bytes for the terminal attached at `index`.
    pub fn input(&self, index: u32, bytes: &[u8]) -> Result<(), ClientError> {
        let mut out = Vec::with_capacity(Input::HEADER + 4 + bytes.len());
        Input::encode(index, bytes, &mut out)?;
        self.writer.send(out)
    }

    /// Text pasted into the terminal attached at `index`, which the daemon brackets as the
    /// program asked. It's queued with the input around it, and the daemon says a refusal as
    /// it says one of input.
    pub fn paste(&self, index: u32, text: &str) -> Result<(), ClientError> {
        let mut out = Vec::with_capacity(Paste::HEADER + 4 + text.len());
        Paste::encode(index, text, &mut out)?;
        self.writer.send(out)
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }

    /// Whether the connection ended, closed here or by the daemon.
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    fn read_loop(
        &self,
        mut stream: Box<dyn Stream>,
        mut decoder: Decoder,
        inbox: &Sender<Message>,
    ) {
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = match stream.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            decoder.feed(&buf[..n]);
            loop {
                match decoder.next_frame() {
                    Ok(Some(frame)) => match Message::decode(frame) {
                        Ok(Message::Response(response)) => {
                            if let Some(tx) = self.pending.lock().remove(&response.req) {
                                let _ = tx.send(response);
                            }
                        }
                        Ok(message) => {
                            let _ = inbox.send(message);
                        }
                        Err(error) => log::warn!("dropping a frame the client can't read: {error}"),
                    },
                    Ok(None) => break,
                    Err(error) => {
                        log::error!("the daemon's stream is out of step: {error}");
                        self.close();
                        return;
                    }
                }
            }
        }
        self.closed.store(true, Ordering::Release);
        self.pending.lock().clear();
    }
}

/// An inbox and its receiving end, for `Connection::over`.
pub fn inbox() -> (Sender<Message>, Receiver<Message>) {
    crossbeam_channel::unbounded()
}
