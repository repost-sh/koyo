//! What goes out to a session's client: its events, and each terminal it shows on a stream of
//! that view's own. A terminal's stream is a lane, the queue between the session's thread,
//! which pushes to it without blocking, and the `Attach` stream that sends it, whose pace is the
//! client's, as HTTP/2's flow control gives it. The lane has a generation: when the client falls
//! too far behind, the generation is bumped and the stream drops what was queued before it on
//! its way out, so a slow client costs bounded memory and gets a fresh snapshot instead. What
//! isn't output, the attach's answer, a refusal and the error that ends the stream, is never
//! dropped. Either stream, as it's dropped, does what it was given to ([`OnDrop`]).

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::task::{Context, Poll};

use bytes::Bytes;
use futures::Stream;
use koyo_proto::term::v1 as pb;
use koyo_term_control::convert::typing_refused;
use koyo_term_control::{ProtocolError, TerminalRecord};
use parking_lot::Mutex;
use tokio::sync::mpsc;
use tokio_stream::wrappers::UnboundedReceiverStream;
use tonic::Status;

/// Queued bytes past which a lane is marked lagging.
pub const HIGH_WATER: usize = 4 << 20;
/// Queued bytes under which a lagging lane is resumed with a snapshot.
pub const LOW_WATER: usize = 1 << 20;
/// Output goes out in pieces of at most this, each one message.
pub const PIECE: usize = 1 << 20;

/// A stream that, as it's dropped, does what it was given to.
pub struct OnDrop<S> {
    stream: S,
    then: Option<Box<dyn FnOnce() + Send>>,
}

impl<S> OnDrop<S> {
    pub fn new(stream: S) -> OnDrop<S> {
        OnDrop { stream, then: None }
    }

    /// Has `then` done as the stream is dropped.
    pub fn on_drop(&mut self, then: impl FnOnce() + Send + 'static) {
        self.then = Some(Box::new(then));
    }
}

impl<S: Stream + Unpin> Stream for OnDrop<S> {
    type Item = S::Item;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<S::Item>> {
        Pin::new(&mut self.get_mut().stream).poll_next(cx)
    }
}

impl<S> Drop for OnDrop<S> {
    fn drop(&mut self) {
        if let Some(then) = self.then.take() {
            then();
        }
    }
}

struct Item {
    message: Result<pb::AttachResponse, Status>,
    len: usize,
    /// The lane's generation it was queued in, for output; `None` for what's never dropped.
    generation: Option<u32>,
}

/// What the lane and its stream share.
#[derive(Default)]
struct Shared {
    queued: AtomicUsize,
    generation: AtomicU32,
}

/// The session's half of a terminal's stream to one view of a client's.
pub struct Lane {
    /// The lane's own, which no other lane of the daemon's has.
    pub id: u64,
    tx: Mutex<Option<mpsc::UnboundedSender<Item>>>,
    shared: Arc<Shared>,
}

/// The stream's half, which the `Attach` call answers with: it ends once the lane is ended and
/// what it held is sent.
pub type LaneStream = OnDrop<Queue>;

/// What the lane queued, as its stream sends it: output of a generation past is dropped.
pub struct Queue {
    items: UnboundedReceiverStream<Item>,
    shared: Arc<Shared>,
}

/// A lane numbered `id`, and its stream.
pub fn lane(id: u64) -> (Arc<Lane>, LaneStream) {
    let (tx, rx) = mpsc::unbounded_channel();
    let shared = Arc::new(Shared::default());
    let lane = Lane {
        id,
        tx: Mutex::new(Some(tx)),
        shared: Arc::clone(&shared),
    };
    let queue = Queue {
        items: UnboundedReceiverStream::new(rx),
        shared,
    };
    (Arc::new(lane), OnDrop::new(queue))
}

impl Lane {
    /// Invalidates the output queued so far.
    pub fn bump(&self) {
        self.shared.generation.fetch_add(1, Ordering::AcqRel);
    }

    /// The terminal attached, and where its stream starts: the stream's first message.
    pub fn attached(&self, terminal: &TerminalRecord, offset: u64) {
        let kind = pb::attach_response::Kind::Attached(pb::Attached {
            terminal: Some(terminal.into()),
            offset,
        });
        self.push(kind, 0, None);
    }

    /// Queues output from `offset` on, in pieces; `false` when the queue is past the
    /// high-water mark, in which case nothing was queued and the lane should be marked lagging.
    pub fn output(&self, offset: u64, bytes: &Bytes) -> bool {
        if self.full(bytes.len()) {
            return false;
        }
        let generation = self.shared.generation.load(Ordering::Acquire);
        let mut at = 0;
        loop {
            let end = (at + PIECE).min(bytes.len());
            let kind = pb::attach_response::Kind::Output(pb::Output {
                offset: offset + at as u64,
                data: bytes.slice(at..end),
            });
            self.push(kind, end - at, Some(generation));
            if end == bytes.len() {
                return true;
            }
            at = end;
        }
    }

    /// Queues a piece of a snapshot; `false` as for [`Lane::output`].
    pub fn snapshot(&self, snapshot: pb::Snapshot) -> bool {
        let len = snapshot.data.len();
        if self.full(len) {
            return false;
        }
        let generation = self.shared.generation.load(Ordering::Acquire);
        self.push(pb::attach_response::Kind::Snapshot(snapshot), len, Some(generation));
        true
    }

    /// Tells the client it fell behind.
    pub fn lagging(&self) {
        self.push(pb::attach_response::Kind::Lagging(pb::Lagging {}), 0, None);
    }

    /// Tells the client what it typed, or a size it asked for, was refused, and why.
    pub fn refused(&self, error: &ProtocolError) {
        self.push(
            pb::attach_response::Kind::Refused(typing_refused(error)),
            0,
            None,
        );
    }

    /// Whether a lagging lane may resume.
    pub fn drained(&self) -> bool {
        self.shared.queued.load(Ordering::Acquire) < LOW_WATER
    }

    /// Whether its stream is gone, or ending.
    pub fn is_closed(&self) -> bool {
        (self.tx.lock().as_ref()).is_none_or(mpsc::UnboundedSender::is_closed)
    }

    /// Ends the stream once what it holds is sent: the view let the terminal go, or its
    /// session or the daemon is going.
    pub fn end(&self) {
        self.tx.lock().take();
    }

    /// Ends the stream with `status` once what it holds is sent.
    pub fn fail(&self, status: Status) {
        self.send(Err(status), 0, None);
        self.end();
    }

    fn full(&self, len: usize) -> bool {
        self.shared.queued.load(Ordering::Acquire) + len > HIGH_WATER
    }

    fn push(&self, kind: pb::attach_response::Kind, len: usize, generation: Option<u32>) {
        let message = pb::AttachResponse { kind: Some(kind) };
        self.send(Ok(message), len, generation);
    }

    fn send(
        &self,
        message: Result<pb::AttachResponse, Status>,
        len: usize,
        generation: Option<u32>,
    ) {
        let tx = self.tx.lock();
        let Some(tx) = tx.as_ref() else {
            return;
        };
        self.shared.queued.fetch_add(len, Ordering::AcqRel);
        let item = Item {
            message,
            len,
            generation,
        };
        if tx.send(item).is_err() {
            self.shared.queued.fetch_sub(len, Ordering::AcqRel);
        }
    }
}

impl Stream for Queue {
    type Item = Result<pb::AttachResponse, Status>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let queue = self.get_mut();
        loop {
            let Some(item) = std::task::ready!(Pin::new(&mut queue.items).poll_next(cx)) else {
                return Poll::Ready(None);
            };
            queue.shared.queued.fetch_sub(item.len, Ordering::AcqRel);
            let current = queue.shared.generation.load(Ordering::Acquire);
            if item.generation.is_none_or(|generation| generation == current) {
                return Poll::Ready(Some(item.message));
            }
        }
    }
}

#[cfg(test)]
mod tests;
