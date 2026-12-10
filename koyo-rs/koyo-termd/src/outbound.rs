//! A client's outbound queue. One writer thread per connection drains frames to the socket;
//! session threads push to it without blocking. Each attached terminal is a lane with a
//! generation: when the client falls too far behind, the lane's generation is bumped and the
//! writer drops that lane's queued output on its way out, so a slow client costs bounded
//! memory and gets a fresh snapshot instead. `docs/terminals.md` 5.4, catch-up.

use std::io::Write as _;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use bytes::Bytes;
use crossbeam_channel::{Receiver, Sender, unbounded};

/// Queued bytes past which a lane is marked lagging.
pub const HIGH_WATER: usize = 4 << 20;
/// Queued bytes under which a lagging lane is resumed with a snapshot.
pub const LOW_WATER: usize = 1 << 20;

/// A terminal's stream to one client; its generation says which queued output still counts.
#[derive(Debug, Default)]
pub struct Lane {
    generation: AtomicU32,
}

impl Lane {
    /// Invalidates everything queued so far on this lane.
    pub fn bump(&self) -> u32 {
        self.generation.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn generation(&self) -> u32 {
        self.generation.load(Ordering::Acquire)
    }
}

struct Item {
    /// The frame, or its headers when `body` follows.
    head: Bytes,
    /// A stream frame's payload, shared with every other client it goes to.
    body: Bytes,
    lane: Option<(Arc<Lane>, u32)>,
}

impl Item {
    fn len(&self) -> usize {
        self.head.len() + self.body.len()
    }
}

/// What a connection's handle and its writer thread share: the connection, which the writer
/// writes to and either ends, and how much is queued.
struct Shared {
    stream: UnixStream,
    /// Bytes queued and not yet written or dropped.
    queued: AtomicUsize,
    closed: AtomicBool,
}

impl Shared {
    /// Ends the connection, once: the writer stops writing, the client reads to the end of what
    /// was written, and the connection's reader sees its end, as when a write failed while the
    /// client says nothing. Each half is shut on its own, as macOS refuses to shut both at once
    /// of a connection whose client shut its writing, and shuts neither.
    fn close(&self) {
        if !self.closed.swap(true, Ordering::AcqRel) {
            let _ = self.stream.shutdown(Shutdown::Write);
            let _ = self.stream.shutdown(Shutdown::Read);
        }
    }
}

/// A connection's outbound queue, the one way frames reach its client. Its writer thread ends
/// once the queue is dropped and what it held is written or dropped, letting go of the
/// connection.
pub struct Outbound {
    tx: Sender<Item>,
    shared: Arc<Shared>,
}

impl Outbound {
    /// Starts the writer thread on `stream` (the connection's writing half).
    pub fn start(stream: UnixStream, name: &str) -> std::io::Result<Outbound> {
        let (tx, rx) = unbounded();
        let shared = Arc::new(Shared {
            stream,
            queued: AtomicUsize::new(0),
            closed: AtomicBool::new(false),
        });
        let writer = Arc::clone(&shared);
        std::thread::Builder::new()
            .name(format!("termd-out-{name}"))
            .spawn(move || drain(&writer, &rx))?;
        Ok(Outbound { tx, shared })
    }

    /// Queues a control frame, which is never dropped.
    pub fn send(&self, bytes: Bytes) {
        self.push(Item {
            head: bytes,
            body: Bytes::new(),
            lane: None,
        });
    }

    /// Queues a stream frame, its headers and its body, on `lane`; `false` when the queue
    /// is past the high-water mark, in which case nothing was queued and the caller should
    /// mark the lane lagging.
    pub fn send_stream(&self, head: Bytes, body: Bytes, lane: &Arc<Lane>) -> bool {
        if self.shared.queued.load(Ordering::Acquire) + head.len() + body.len() > HIGH_WATER {
            return false;
        }
        self.push(Item {
            head,
            body,
            lane: Some((Arc::clone(lane), lane.generation())),
        });
        true
    }

    /// Whether a lagging lane may resume.
    pub fn drained(&self) -> bool {
        self.shared.queued.load(Ordering::Acquire) < LOW_WATER
    }

    pub fn is_closed(&self) -> bool {
        self.shared.closed.load(Ordering::Acquire)
    }

    /// Ends the connection once what's queued is written, or at `deadline`, whichever is
    /// first: the daemon's last answers reach their clients before it goes.
    pub fn close_after(&self, deadline: std::time::Instant) {
        while self.shared.queued.load(Ordering::Acquire) > 0
            && !self.is_closed()
            && std::time::Instant::now() < deadline
        {
            std::thread::park_timeout(std::time::Duration::from_millis(2));
        }
        self.close();
    }

    /// Ends the connection: the writer stops, the client reads to the end of what was written,
    /// and the connection's reader sees its end.
    pub fn close(&self) {
        self.shared.close();
    }

    fn push(&self, item: Item) {
        if self.is_closed() {
            return;
        }
        self.shared.queued.fetch_add(item.len(), Ordering::AcqRel);
        if self.tx.send(item).is_err() {
            self.shared.closed.store(true, Ordering::Release);
        }
    }
}

/// Writes what `rx` brings to the connection, in order, until the queue is dropped; past the
/// connection's end, or a write that failed, what comes is dropped.
fn drain(shared: &Shared, rx: &Receiver<Item>) {
    let mut stream = &shared.stream;
    while let Ok(item) = rx.recv() {
        let len = item.len();
        let stale = item
            .lane
            .as_ref()
            .is_some_and(|(lane, generation)| lane.generation() != *generation);
        if !stale
            && !shared.closed.load(Ordering::Acquire)
            && let Err(error) = stream
                .write_all(&item.head)
                .and_then(|()| stream.write_all(&item.body))
        {
            log::debug!("connection closed while writing: {error}");
            shared.close();
        }
        shared.queued.fetch_sub(len, Ordering::AcqRel);
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;

    use super::*;

    #[test]
    fn writes_in_order_and_drops_stale_lanes() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let outbound = Outbound::start(ours, "test").unwrap();
        let lane = Arc::new(Lane::default());
        outbound.send(Bytes::from_static(b"a"));
        assert!(outbound.send_stream(Bytes::from_static(b"b"), Bytes::new(), &lane));
        lane.bump();
        assert!(outbound.send_stream(Bytes::from_static(b""), Bytes::from_static(b"c"), &lane));
        outbound.send(Bytes::from_static(b"d"));
        outbound.send(Bytes::from(vec![b'e'; HIGH_WATER]));
        assert!(!outbound.send_stream(Bytes::from_static(b"f"), Bytes::new(), &lane));
        let mut read = Vec::new();
        let mut theirs = theirs;
        theirs
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        let mut buf = vec![0u8; 1 << 16];
        while read.len() < 3 + HIGH_WATER {
            let n = match theirs.read(&mut buf) {
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                read => read.unwrap(),
            };
            assert!(n > 0);
            read.extend_from_slice(&buf[..n]);
        }
        let head: String = read.iter().take(3).map(|&b| b as char).collect();
        assert!(head == "acd" || head == "abc", "{head}");
        assert_eq!(
            read.len(),
            if head == "acd" {
                3 + HIGH_WATER
            } else {
                4 + HIGH_WATER
            }
        );
        outbound.close();
        assert!(outbound.is_closed());
    }

    /// A queue on a connection, and its client's side, which reads in time or fails.
    fn connected() -> (Outbound, UnixStream) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        theirs
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        (Outbound::start(ours, "test").unwrap(), theirs)
    }

    /// Everything `theirs` reads until the connection's end.
    fn read_to_end(mut theirs: UnixStream) -> Vec<u8> {
        let mut read = Vec::new();
        theirs.read_to_end(&mut read).unwrap();
        read
    }

    /// A client that shut its own writing, as the gateway does once its side ended, still
    /// reads its last frames and then the end, which macOS wouldn't give it had both halves been
    /// shut at once.
    #[test]
    fn a_client_that_shut_its_writing_reads_to_the_connection_s_end() {
        let (outbound, theirs) = connected();
        theirs.shutdown(Shutdown::Write).unwrap();
        outbound.send(Bytes::from_static(b"last"));
        outbound.close_after(std::time::Instant::now() + std::time::Duration::from_secs(5));
        assert_eq!(read_to_end(theirs), b"last");
        drop(outbound);
    }

    /// Closing the connection ends its reading too: its reader, waiting on a client that says
    /// nothing, sees the end at once, as when the writer closes the connection on a failed write.
    #[test]
    fn closing_the_connection_ends_its_reading() {
        let (ours, _theirs) = UnixStream::pair().unwrap();
        let mut reading = ours.try_clone().unwrap();
        reading
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        let outbound = Outbound::start(ours, "test").unwrap();
        outbound.close();
        assert_eq!(reading.read(&mut [0u8; 16]).unwrap(), 0);
    }

    /// Dropping the queue ends its writer once what it held is written, which lets go of the
    /// connection: the client reads the end.
    #[test]
    fn a_dropped_queue_writes_what_it_held_and_lets_go_of_the_connection() {
        let (outbound, theirs) = connected();
        outbound.send(Bytes::from_static(b"last"));
        drop(outbound);
        assert_eq!(read_to_end(theirs), b"last");
    }
}
