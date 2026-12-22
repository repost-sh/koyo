//! The gateway's connections with other devices, by the key each proved: the connections members
//! opened to its front door, each with what ends it, and the exchanges of the pool and its records
//! running on them and on the gateway's own connections to hosts (`out`), each with its queue.
//!
//! What goes out on an exchange is queued for it, so whoever sends, a change to the pool or the
//! records, goes on at once and no peer that stops reading holds up anyone else: the exchange's
//! stream takes from its queue as HTTP/2 lets it send. A peer whose queue holds more than
//! [`LIMIT`] bytes isn't reading, and its exchange ends. What an exchange opens with, the whole
//! pool and the whole set of records, goes before the queue and never counts against it.

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::task::{Context, Poll};

use koyo_gateway_control::records::PAGE;
use koyo_gateway_control::{DeviceId, Pool, Record};
use koyo_proto::pool::v1 as pb;
use parking_lot::Mutex;
use prost::Message as _;
use tokio::sync::{Notify, mpsc};
use tokio_stream::Stream;
use tonic::Status;

/// The bytes an exchange's queue may hold before its peer counts as no longer reading: the
/// largest pages of records, several times over.
pub const LIMIT: usize = 16 * 1024 * 1024;

/// What an exchange carries after its opening: a change to the pool, records, or that this
/// host's app started, which only a host says.
#[derive(Clone, Debug)]
pub enum Said {
    Pool(pb::Pool),
    Records(pb::RecordsPage),
    AppStarted,
}

impl Said {
    /// What it weighs on the wire.
    fn size(&self) -> usize {
        match self {
            Said::Pool(pool) => pool.encoded_len(),
            Said::Records(page) => page.encoded_len(),
            Said::AppStarted => pb::AppStarted {}.encoded_len(),
        }
    }

    /// `pool` as an exchange says it.
    pub fn pool(pool: &Pool) -> Said {
        Said::Pool(pool.clone().into())
    }

    /// `records` as pages, [`PAGE`] records a page, each the last of its set when `whole` is
    /// false, a change being a set of its own; else only the last is, and one empty page says a
    /// whole set that's empty.
    pub fn pages(records: &[Record], whole: bool) -> Vec<Said> {
        let count = records.len().div_ceil(PAGE).max(usize::from(whole));
        (0..count)
            .map(|n| {
                Said::Records(pb::RecordsPage {
                    records: (records.iter().skip(n * PAGE).take(PAGE))
                        .cloned()
                        .map(Into::into)
                        .collect(),
                    last: !whole || n + 1 == count,
                })
            })
            .collect()
    }
}

/// An exchange's queue, from whoever sends.
struct Queue {
    items: Mutex<Option<mpsc::UnboundedSender<Result<Said, Status>>>>,
    queued: Arc<AtomicUsize>,
}

impl Queue {
    fn send(&self, said: Said) {
        let size = said.size();
        let mut items = self.items.lock();
        let Some(sending) = items.as_ref() else {
            return;
        };
        let queued = self.queued.fetch_add(size, Ordering::AcqRel) + size;
        if queued > LIMIT {
            let full = format!("{queued} bytes wait for this exchange: its peer isn't reading");
            let _ = sending.send(Err(Status::resource_exhausted(full)));
            *items = None;
            return;
        }
        if sending.send(Ok(said)).is_err() {
            *items = None;
        }
    }

    /// Ends the exchange once what's queued went out.
    fn close(&self) {
        self.items.lock().take();
    }

    /// Ends the exchange with `status`, once what's queued went out.
    fn send_status(&self, status: Status) {
        if let Some(sending) = self.items.lock().take() {
            let _ = sending.send(Err(status));
        }
    }
}

/// What's queued for an exchange, as its stream takes it.
pub struct Queued {
    items: mpsc::UnboundedReceiver<Result<Said, Status>>,
    queued: Arc<AtomicUsize>,
}

impl Stream for Queued {
    type Item = Result<Said, Status>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let queued = self.get_mut();
        let next = queued.items.poll_recv(cx);
        if let Poll::Ready(Some(Ok(said))) = &next {
            queued.queued.fetch_sub(said.size(), Ordering::AcqRel);
        }
        next
    }
}

struct Exchange {
    peer: DeviceId,
    /// Whether the peer keeps the pool's records, which go to it only then.
    keeps_records: bool,
    queue: Queue,
}

/// The connections and exchanges up, by peer.
#[derive(Default)]
pub struct Peers {
    inner: Mutex<Inner>,
    next: AtomicU64,
}

#[derive(Default)]
struct Inner {
    /// Each member's connections to the front door, by number, each with what ends it.
    connections: HashMap<DeviceId, HashMap<u64, Arc<Notify>>>,
    exchanges: HashMap<u64, Exchange>,
}

impl Peers {
    /// Whether a connection `device` opened to the front door is up.
    pub fn is_connected(&self, device: &DeviceId) -> bool {
        self.inner.lock().connections.contains_key(device)
    }

    /// Keeps a connection of `device`'s, which `cut` ends: its number.
    pub fn enlist(&self, device: DeviceId, cut: Arc<Notify>) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut inner = self.inner.lock();
        inner.connections.entry(device).or_default().insert(id, cut);
        id
    }

    /// Lets go of connection `id` of `device`'s, which ended.
    pub fn unlist(&self, device: &DeviceId, id: u64) {
        let mut inner = self.inner.lock();
        if let Some(connections) = inner.connections.get_mut(device) {
            connections.remove(&id);
            if connections.is_empty() {
                inner.connections.remove(device);
            }
        }
    }

    /// Keeps an exchange with `peer`: its number, and what is queued for it from now on.
    pub fn exchange(&self, peer: DeviceId, keeps_records: bool) -> (u64, Queued) {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (sending, items) = mpsc::unbounded_channel();
        let queued = Arc::new(AtomicUsize::new(0));
        let queue = Queue {
            items: Mutex::new(Some(sending)),
            queued: Arc::clone(&queued),
        };
        let exchange = Exchange {
            peer,
            keeps_records,
            queue,
        };
        self.inner.lock().exchanges.insert(id, exchange);
        (id, Queued { items, queued })
    }

    /// Lets go of exchange `id`, which ended.
    pub fn forget_exchange(&self, id: u64) {
        self.inner.lock().exchanges.remove(&id);
    }

    /// Ends exchange `id` with `status`, once what's queued for it went out.
    pub fn fail_exchange(&self, id: u64, status: Status) {
        if let Some(exchange) = self.inner.lock().exchanges.remove(&id) {
            exchange.queue.send_status(status);
        }
    }

    /// Queues the pool `change` on every exchange but those with `except`.
    pub fn send_pool(&self, change: &Pool, except: Option<DeviceId>) {
        self.send_where(&[Said::pool(change)], |exchange| {
            Some(exchange.peer) != except
        });
    }

    /// Queues `records`, a page at a time, on every exchange whose peer keeps them but those
    /// with `except`.
    pub fn send_records(&self, records: &[Record], except: Option<DeviceId>) {
        if records.is_empty() {
            return;
        }
        let pages = Said::pages(records, false);
        self.send_where(&pages, |exchange| {
            exchange.keeps_records && Some(exchange.peer) != except
        });
    }

    /// Queues that this host's app started on every exchange whose peer keeps no records, a
    /// phone's.
    pub fn send_app_started(&self) {
        self.send_where(&[Said::AppStarted], |exchange| !exchange.keeps_records);
    }

    fn send_where(&self, said: &[Said], to: impl Fn(&Exchange) -> bool) {
        let inner = self.inner.lock();
        for exchange in inner.exchanges.values().filter(|exchange| to(exchange)) {
            for said in said {
                exchange.queue.send(said.clone());
            }
        }
    }

    /// Ends every connection and exchange of `device`'s, removed from the pool: each exchange
    /// once what's queued for it went out, the change that removed it among it, and each
    /// connection as the front door ends one, with a GOAWAY first.
    pub fn cut(&self, device: &DeviceId) {
        let mut inner = self.inner.lock();
        inner.exchanges.retain(|_, exchange| {
            let theirs = exchange.peer == *device;
            if theirs {
                exchange.queue.close();
            }
            !theirs
        });
        for cut in inner
            .connections
            .remove(device)
            .into_iter()
            .flat_map(HashMap::into_values)
        {
            cut.notify_one();
        }
    }
}
