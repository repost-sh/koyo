//! A control connection's writer (`docs/remote.md` 5.3), as the terminal daemon writes to its
//! clients (`koyo-termd`'s `outbound`): one thread per connection drains its frames to the
//! socket, and whoever sends, the heartbeat, a change to the pool or the records, an answer to a
//! request, queues the frame and goes on at once. So a peer that stops reading holds up only its
//! own writer, and is let go: its connection is closed once a write has made no progress for the
//! connection's write timeout, or once what waits for it passes [`LIMIT`].
//!
//! What the connection opens with, the whole pool and the whole set of records, the writer
//! writes first, as fast as the peer reads it, before the queue: so the records, however many,
//! never count against the limit, and what's queued meanwhile follows them.

use std::io::Write as _;
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crossbeam_channel::{Receiver, Sender, unbounded};
use koyo_gateway_control::DeviceId;
use koyo_gateway_control::framing::MAX_FRAME;

/// The bytes a connection's queue may hold before its peer counts as no longer reading: the
/// largest frames, several times over.
pub const LIMIT: usize = 4 * MAX_FRAME;

/// A frame, encoded once for every connection it goes to.
pub type Frame = Arc<[u8]>;

pub struct Outbound {
    queue: Sender<Frame>,
    shared: Arc<Shared>,
}

/// What the writer thread holds too. The queue's sender isn't in it, so the thread ends once the
/// last [`Outbound`] is gone.
struct Shared {
    peer: DeviceId,
    stream: TcpStream,
    /// Bytes queued and not yet written or dropped.
    queued: AtomicUsize,
    closed: AtomicBool,
}

impl Shared {
    fn close(&self) {
        if !self.closed.swap(true, Ordering::AcqRel) {
            let _ = self.stream.shutdown(Shutdown::Both);
        }
    }
}

/// What drains an [`Outbound`]'s queue, until its thread is started.
pub struct Writer {
    shared: Arc<Shared>,
    frames: Receiver<Frame>,
}

impl Writer {
    /// Writes `opening` to the socket on a thread of its own, then drains the queue, frames
    /// queued already first.
    pub fn start(self, opening: Vec<Frame>) -> std::io::Result<()> {
        std::thread::Builder::new()
            .name("gateway-link-out".into())
            .spawn(move || {
                if open(&self.shared, &opening) {
                    drain(&self.shared, &self.frames);
                }
            })
            .map(drop)
    }
}

impl Outbound {
    /// The queue of `stream`, the connection to `peer`, whose write timeout says how long a
    /// write may make no progress; and its writer, to start once the connection is kept.
    pub fn new(stream: TcpStream, peer: DeviceId) -> (Outbound, Writer) {
        let (queue, frames) = unbounded();
        let shared = Arc::new(Shared {
            peer,
            stream,
            queued: AtomicUsize::new(0),
            closed: AtomicBool::new(false),
        });
        let writer = Writer {
            shared: Arc::clone(&shared),
            frames,
        };
        (Outbound { queue, shared }, writer)
    }

    /// Queues `frame`. A connection whose queue it would take past [`LIMIT`] is closed instead.
    pub fn send(&self, frame: &Frame) {
        if self.shared.closed.load(Ordering::Acquire) {
            return;
        }
        let queued = self.shared.queued.fetch_add(frame.len(), Ordering::AcqRel) + frame.len();
        if queued > LIMIT {
            log::warn!(
                "closing the control connection to {}: {queued} bytes wait for it",
                self.shared.peer
            );
            self.shared.queued.fetch_sub(frame.len(), Ordering::AcqRel);
            self.close();
            return;
        }
        if self.queue.send(Arc::clone(frame)).is_err() {
            self.close();
        }
    }

    /// Ends the connection: the writer stops writing, and a reader of the stream sees it end.
    pub fn close(&self) {
        self.shared.close();
    }
}

/// Writes `opening`; false, the connection closed, when a write fails.
fn open(shared: &Shared, opening: &[Frame]) -> bool {
    let mut stream = &shared.stream;
    for frame in opening {
        if let Err(error) = stream.write_all(frame) {
            log::info!("closing the control connection to {}: {error}", shared.peer);
            shared.close();
            return false;
        }
    }
    true
}

fn drain(shared: &Shared, frames: &Receiver<Frame>) {
    let mut stream = &shared.stream;
    while let Ok(frame) = frames.recv() {
        if !shared.closed.load(Ordering::Acquire)
            && let Err(error) = stream.write_all(&frame)
        {
            log::info!("closing the control connection to {}: {error}", shared.peer);
            shared.close();
        }
        shared.queued.fetch_sub(frame.len(), Ordering::AcqRel);
    }
}
