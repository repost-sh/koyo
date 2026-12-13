//! A connection to the agent host (`docs/chat.md` 4.1, 5.1): one reader thread reads the host's
//! lines, a reply goes back to the request waiting for it, and events land in a channel whose
//! end says the connection ended. It's made over a stream already connected to the host,
//! however it was reached (`koyo_frame::Stream`); starting this machine's own host is
//! `koyo_agent::client`'s.

use std::collections::HashMap;
use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, bounded};
use koyo_frame::{Behind, Side, Stream};
use parking_lot::Mutex;
use serde_json::value::RawValue;

mod piped;

pub use piped::{Piped, piped};

use crate::protocol::events::Event;
use crate::protocol::methods::{Hello, HelloParams, HelloResult, Method};
use crate::protocol::wire::{self, ErrorCode, Inbound, MAX_LINE_BYTES, WireError};

/// Reaches a host's agent host, however it's reached: a connection nothing has been said on yet,
/// which a client says its hello on, or a pipe is asked on (`piped`).
pub type Connector = Box<dyn Fn() -> io::Result<UnixStream> + Send + Sync>;

/// How long a request may take before the caller gives up on it.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug)]
pub enum ClientError {
    Io(io::Error),
    /// A request that can't be written, or a result that isn't its method's.
    Json(serde_json::Error),
    /// The host refused the request.
    Host(WireError),
    /// The connection ended before the answer came.
    Closed,
    Timeout,
    /// A host of another build is in use; only the person can choose to stop it
    /// (`docs/chat.md` C9).
    OtherBuild,
    /// The host speaks another protocol, so it answers only `shutdown`: the side behind, and
    /// the release it needs.
    Mismatch(Behind),
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClientError::Io(error) => write!(f, "{error}"),
            ClientError::Json(error) => write!(f, "{error}"),
            ClientError::Host(error) => f.write_str(&error.message),
            ClientError::Closed => f.write_str("the agent host closed the connection"),
            ClientError::Timeout => f.write_str("the agent host didn't answer in time"),
            ClientError::OtherBuild => f.write_str("the agent host is another build's, in use"),
            ClientError::Mismatch(Behind {
                side: Side::Client,
                needs,
            }) => write!(
                f,
                "this Koyo is behind the agent host, and needs Koyo {needs} or later"
            ),
            ClientError::Mismatch(Behind {
                side: Side::Host,
                needs,
            }) => write!(
                f,
                "the agent host is behind this Koyo, and needs Koyo {needs} or later"
            ),
        }
    }
}

impl std::error::Error for ClientError {}

impl From<io::Error> for ClientError {
    fn from(error: io::Error) -> Self {
        ClientError::Io(error)
    }
}

impl From<serde_json::Error> for ClientError {
    fn from(error: serde_json::Error) -> Self {
        ClientError::Json(error)
    }
}

/// What the host answered `hello`: one that can't read it answers `bad_request`, as a host before
/// the client's protocol does a kind of client it doesn't know, and is the side behind.
fn met(
    hello: &HelloParams,
    answered: Result<HelloResult, ClientError>,
) -> Result<HelloResult, ClientError> {
    match answered {
        Err(ClientError::Host(WireError {
            code: ErrorCode::BadRequest,
            ..
        })) => Err(ClientError::Mismatch(Behind {
            side: Side::Host,
            needs: hello.release.clone(),
        })),
        answered => answered,
    }
}

/// A mark a client puts in its events where the answer to one of its requests came: whatever
/// the host sent before that answer is before the mark (`AgentClient::ordered_marked`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Mark(pub u64);

/// What a connection hears besides the answers: the host's events, in the order it sent them,
/// and where among them the answer to a marked request came.
#[derive(Clone, Debug)]
pub enum Heard {
    Event(Box<Event>),
    Answered(Mark),
}

/// A connection that said hello: what the host answered, and the events it sends.
pub struct Connected {
    pub client: Client,
    /// Whom the hello met, of whatever protocol.
    pub hello: HelloResult,
    /// How the client and the host stand when their protocols differ: the host then answers
    /// only `shutdown`.
    pub mismatch: Option<Behind>,
    /// The host's events, in order, with the marks of marked requests where their answers came;
    /// disconnected once the connection ends.
    pub events: Receiver<Heard>,
}

impl Connected {
    /// The connection, if the host speaks the client's protocol; else how the two stand.
    pub fn agreed(mut self) -> Result<Connected, ClientError> {
        match self.mismatch.take() {
            Some(mismatch) => Err(ClientError::Mismatch(mismatch)),
            None => Ok(self),
        }
    }
}

type Reply = Result<Box<RawValue>, WireError>;

/// What the reader thread shares with the client: the requests waiting for their replies, and
/// the marks to put in the events where some of them come.
#[derive(Default)]
struct Waiting {
    replies: Mutex<HashMap<u64, Sender<Reply>>>,
    marks: Mutex<HashMap<u64, Mark>>,
    closed: AtomicBool,
}

/// A live connection, usable from any thread. Dropping it ends the connection.
pub struct Client {
    writer: Mutex<Box<dyn Stream>>,
    next_id: AtomicU64,
    waiting: Arc<Waiting>,
}

impl Client {
    /// Says `hello` over `stream`, connected to the host, with the reader thread started
    /// first, which sends every event to the connection's channel. A host of another protocol
    /// answers too, and the connection says how the two stand.
    pub fn over(stream: impl Stream, hello: &HelloParams) -> Result<Connected, ClientError> {
        let stream: Box<dyn Stream> = Box::new(stream);
        let reader = stream.try_clone()?;
        let waiting = Arc::new(Waiting::default());
        let (tx, events) = crossbeam_channel::unbounded();
        let for_reader = Arc::clone(&waiting);
        std::thread::Builder::new()
            .name("agent-client-read".into())
            .spawn(move || read_loop(reader, &for_reader, &tx))?;
        let client = Client {
            writer: Mutex::new(stream),
            next_id: AtomicU64::new(1),
            waiting,
        };
        let answered = met(hello, client.request::<Hello>(hello))?;
        Ok(Connected {
            mismatch: Behind::between(
                (hello.protocol, &hello.release),
                (answered.protocol, &answered.release),
            ),
            client,
            hello: answered,
            events,
        })
    }

    /// Asks the host for `M` and waits for the answer.
    pub fn request<M: Method>(&self, params: &M::Params) -> Result<M::Result, ClientError> {
        self.request_within::<M>(params, REQUEST_TIMEOUT)
    }

    /// Asks the host for `M` and waits for the answer, and puts `mark` in the events where the
    /// answer comes, after whatever the host sent before it.
    pub fn request_marked<M: Method>(
        &self,
        params: &M::Params,
        mark: Mark,
    ) -> Result<M::Result, ClientError> {
        self.asking::<M>(params, REQUEST_TIMEOUT, Some(mark))
    }

    /// Asks the host for `M` and waits `timeout` at most for the answer.
    pub fn request_within<M: Method>(
        &self,
        params: &M::Params,
        timeout: Duration,
    ) -> Result<M::Result, ClientError> {
        self.asking::<M>(params, timeout, None)
    }

    fn asking<M: Method>(
        &self,
        params: &M::Params,
        timeout: Duration,
        mark: Option<Mark>,
    ) -> Result<M::Result, ClientError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let line = wire::request_line::<M>(id, params)?;
        if line.len() > MAX_LINE_BYTES {
            return Err(ClientError::Io(io::Error::other(format!(
                "a {} request is longer than a line may be",
                M::NAME
            ))));
        }
        let (tx, rx) = bounded(1);
        self.waiting.replies.lock().insert(id, tx);
        if let Some(mark) = mark {
            self.waiting.marks.lock().insert(id, mark);
        }
        let written = self.writer.lock().write_all(line.as_bytes());
        if let Err(error) = written {
            self.waiting.replies.lock().remove(&id);
            self.waiting.marks.lock().remove(&id);
            self.close();
            return Err(error.into());
        }
        match rx.recv_timeout(timeout) {
            Ok(Ok(result)) => Ok(serde_json::from_str(result.get())?),
            Ok(Err(error)) => Err(ClientError::Host(error)),
            Err(RecvTimeoutError::Timeout) => {
                self.waiting.replies.lock().remove(&id);
                Err(ClientError::Timeout)
            }
            Err(RecvTimeoutError::Disconnected) => Err(ClientError::Closed),
        }
    }

    pub fn close(&self) {
        self.waiting.closed.store(true, Ordering::Release);
        let _ = self.writer.lock().shutdown(std::net::Shutdown::Both);
    }

    /// Whether the connection ended, closed here or by the host.
    pub fn is_closed(&self) -> bool {
        self.waiting.closed.load(Ordering::Acquire)
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.close();
    }
}

/// Reads the host's lines until the connection ends, then tells whoever waits that no answer
/// comes; the events channel disconnects as the thread ends with its sender. A marked request's
/// mark goes into the events as its answer comes, behind every event read before it.
fn read_loop(stream: Box<dyn Stream>, waiting: &Waiting, events: &Sender<Heard>) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let limit = u64::try_from(MAX_LINE_BYTES).map_or(u64::MAX, |limit| limit + 1);
    loop {
        line.clear();
        match (&mut reader).take(limit).read_line(&mut line) {
            Ok(0) => break,
            Ok(_) if !line.ends_with('\n') => {
                if line.len() > MAX_LINE_BYTES {
                    log::error!("the agent host sent a line longer than the limit");
                }
                break;
            }
            Ok(_) => {}
            Err(error) => {
                log::error!("the agent host's stream is out of step: {error}");
                break;
            }
        }
        match wire::read(&line) {
            Ok(Inbound::Reply {
                id: Some(id),
                outcome,
            }) => {
                if let Some(mark) = waiting.marks.lock().remove(&id) {
                    let _ = events.send(Heard::Answered(mark));
                }
                if let Some(tx) = waiting.replies.lock().remove(&id) {
                    let _ = tx.send(outcome);
                }
            }
            Ok(Inbound::Reply { id: None, outcome }) => {
                log::warn!("the agent host couldn't read a request: {outcome:?}");
            }
            Ok(Inbound::Event(event)) => {
                let _ = events.send(Heard::Event(Box::new(event)));
            }
            Err(error) => log::warn!("dropping a line the client can't read: {error}"),
        }
    }
    waiting.closed.store(true, Ordering::Release);
    waiting.replies.lock().clear();
    waiting.marks.lock().clear();
}
