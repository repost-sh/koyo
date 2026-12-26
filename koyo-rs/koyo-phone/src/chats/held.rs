//! In-memory state of open, opening, and recently cached threads for `chats`.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use koyo_chat_api::events::Event;
use koyo_chat_api::ids::ThreadId;
use koyo_chat_api::methods::{Seen, ThreadSnapshot};
use koyo_chat_api::replica::Replica;
use koyo_chat_api::timeline::unread;
use koyo_chat_api::verbosity::Verbosity;
use koyo_pool_api::DeviceId;

use crate::feed::Feed;
use crate::update::{ThreadView, Update};

/// How many recently closed or preloaded threads to retain in memory so reopening them uses an
/// incremental `since_seq` catch-up instead of re-fetching full history.
pub(super) const CACHED_THREADS: usize = 36;

/// What `Open` holds under its one lock, so a thread is laid out and handed on at the verbosity
/// of the moment, in the order the two change.
#[derive(Default)]
pub(super) struct Held {
    pub(super) threads: HashMap<(DeviceId, ThreadId), Slot>,
    pub(super) cached: HashMap<(DeviceId, ThreadId), CachedReplica>,
    pub(super) verbosity: Verbosity,
    /// When the person came back to each thread open here, and since when they hadn't read it.
    pub(super) back: HashMap<(DeviceId, ThreadId), Seen>,
    next_generation: u64,
    next_touch: u64,
}

/// A recently closed or preloaded thread's replica, with the verbosity last published for it and
/// an LRU recency stamp.
pub(super) struct CachedReplica {
    pub(super) replica: Box<Replica>,
    pub(super) verbosity: Verbosity,
    pub(super) touched: u64,
}

/// An entry for a thread being followed on a host: while `open_thread` is in flight, live events
/// arriving on the follow thread are buffered instead of dropped, then replayed onto the snapshot.
pub(super) enum Slot {
    Opening {
        generation: u64,
        pending: Vec<Event>,
        cached: Option<CachedReplica>,
    },
    /// Its opening was cut off with its host's connection, or its host is out of reach: it's opened
    /// as the host is reached again (`super::opening::reopen`).
    Waiting,
    Open(Box<Replica>),
}

/// A thread reserved to be opened ([`Held::begin_open`]).
pub(super) struct Begun {
    pub(super) key: (DeviceId, ThreadId),
    pub(super) generation: u64,
    pub(super) since_seq: Option<u64>,
}

/// The payload produced by `open_thread` or `snapshot_thread` outside `Held`'s lock: a full
/// `Replica` built on a cold open, or an incremental `ThreadSnapshot` delta to merge onto the
/// cached replica.
pub(super) enum OpenOutcome {
    Full(Box<Replica>),
    Delta(Box<ThreadSnapshot>),
}

impl OpenOutcome {
    /// Wraps `snapshot` as an incremental delta when `incremental` is true, or as a full replica.
    pub(super) fn from_snapshot(snapshot: ThreadSnapshot, incremental: bool) -> Self {
        if incremental {
            Self::Delta(Box::new(snapshot))
        } else {
            Self::Full(Box::new(Replica::new(snapshot)))
        }
    }
}

impl Held {
    /// Returns the local open, opening-cached, or LRU-cached replica for `key`, if any.
    pub(super) fn replica(&self, key: &(DeviceId, ThreadId)) -> Option<&Replica> {
        match self.threads.get(key) {
            Some(Slot::Open(replica)) => Some(replica.as_ref()),
            Some(Slot::Opening {
                cached: Some(cached),
                ..
            }) => Some(cached.replica.as_ref()),
            _ => self.cached.get(key).map(|entry| entry.replica.as_ref()),
        }
    }

    /// The person came back to thread `key`, as its host noted in `seen`: its timeline marks what was
    /// said since they last read it, handed on when that marks anything, or no longer does.
    pub(super) fn came_back(&mut self, key: (DeviceId, ThreadId), seen: Seen, feed: &Feed) {
        let Some(slot) = self.threads.get(&key) else {
            return;
        };
        if let Slot::Open(replica) = slot {
            let marks = |back: &Seen| unread(replica, back).is_some();
            if marks(&seen) || self.back.get(&key).is_some_and(marks) {
                publish_thread(feed, key.0, replica, self.verbosity, Some(&seen));
            }
        }
        self.back.insert(key, seen);
    }

    /// Stores `replica` in the bounded LRU cache, evicting the least recently used entry if full.
    pub(super) fn cache(
        &mut self,
        key: (DeviceId, ThreadId),
        replica: Box<Replica>,
        verbosity: Verbosity,
    ) {
        let touched = self.next_touch;
        self.next_touch = self.next_touch.wrapping_add(1);
        self.cached.insert(
            key,
            CachedReplica {
                replica,
                verbosity,
                touched,
            },
        );
        while self.cached.len() > CACHED_THREADS {
            let Some(oldest) = self
                .cached
                .iter()
                .min_by_key(|(_, entry)| entry.touched)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            self.cached.remove(&oldest);
        }
    }

    /// Reserves `key` in [`Slot::Opening`], returning its generation token and the cached `seq` if
    /// the thread can catch up incrementally instead of fetching full history.
    pub(super) fn begin_open(
        &mut self,
        key: (DeviceId, ThreadId),
        feed: &Feed,
    ) -> (u64, Option<u64>) {
        let generation = self.next_generation;
        self.next_generation = self.next_generation.wrapping_add(1);
        let mut cached = self.cached.remove(&key);
        let since_seq = cached.as_mut().map(|existing| {
            if existing.verbosity != self.verbosity {
                publish_thread(feed, key.0, &existing.replica, self.verbosity, self.back.get(&key));
                existing.verbosity = self.verbosity;
            }
            existing.replica.seq()
        });
        self.threads.insert(
            key,
            Slot::Opening {
                generation,
                pending: Vec::new(),
                cached,
            },
        );
        (generation, since_seq)
    }

    /// Reserves each thread [`Slot::Waiting`] on `host` as [`Self::begin_open`] does, all at once, so
    /// one left since is opened no more.
    pub(super) fn begin_waiting(
        &mut self,
        host: DeviceId,
        feed: &Feed,
    ) -> Vec<Begun> {
        let waiting: Vec<_> = (self.threads.iter())
            .filter(|((on, _), slot)| *on == host && matches!(slot, Slot::Waiting))
            .map(|(key, _)| key.clone())
            .collect();
        (waiting.into_iter())
            .map(|key| {
                let (generation, since_seq) = self.begin_open(key.clone(), feed);
                Begun {
                    key,
                    generation,
                    since_seq,
                }
            })
            .collect()
    }

    /// Removes `key` if it is still the [`Slot::Opening`] reservation for `generation`, or leaves it
    /// [`Slot::Waiting`] when `cut_off`, restoring any cached replica back into the LRU cache.
    pub(super) fn abort_open(&mut self, key: (DeviceId, ThreadId), generation: u64, cut_off: bool) {
        let Entry::Occupied(mut entry) = self.threads.entry(key.clone()) else {
            return;
        };
        if !matches!(entry.get(), Slot::Opening { generation: g, .. } if *g == generation) {
            return;
        }
        let aborted = if cut_off {
            entry.insert(Slot::Waiting)
        } else {
            entry.remove()
        };
        if let Slot::Opening {
            cached: Some(cached),
            ..
        } = aborted
        {
            self.cache(key, cached.replica, cached.verbosity);
        }
    }

    /// Installs `outcome` into `key` if it is still opening for `generation`, replaying buffered
    /// events and publishing [`Update::Thread`] when new data arrived. Returns `true` when `key`
    /// was left while opening so the caller should close the server stream.
    pub(super) fn finish_open(
        &mut self,
        key: &(DeviceId, ThreadId),
        generation: u64,
        outcome: OpenOutcome,
        feed: &Feed,
    ) -> bool {
        let Some(slot) = self.threads.get_mut(key) else {
            return true;
        };
        let Slot::Opening {
            generation: g,
            pending,
            cached,
        } = slot
        else {
            return false;
        };
        if *g != generation {
            return false;
        }
        let pending = std::mem::take(pending);
        let has_pending = !pending.is_empty();
        let (mut replica, changed) = merge_outcome(cached.take(), outcome, self.verbosity);
        replay(&mut replica, pending);
        let back = self.back.get(key);
        let marks = back.is_some_and(|back| unread(&replica, back).is_some());
        if changed || has_pending || marks {
            publish_thread(feed, key.0, &replica, self.verbosity, back);
        }
        *slot = Slot::Open(replica);
        false
    }

    /// Removes `key` from open threads, preserving its replica in the LRU cache for fast re-open.
    pub(super) fn leave(&mut self, key: &(DeviceId, ThreadId)) {
        self.back.remove(key);
        match self.threads.remove(key) {
            Some(Slot::Open(replica)) => {
                let verbosity = self.verbosity;
                self.cache(key.clone(), replica, verbosity);
            }
            Some(Slot::Opening {
                cached: Some(cached),
                ..
            }) => {
                self.cache(key.clone(), cached.replica, cached.verbosity);
            }
            _ => {}
        }
    }

    /// Stores a preloaded snapshot for `key` if the thread is not actively open, publishing
    /// [`Update::Thread`] (reusing `prebuilt` when verbosity still matches) whenever it is new or
    /// changed.
    pub(super) fn finish_warm(
        &mut self,
        key: (DeviceId, ThreadId),
        outcome: OpenOutcome,
        prebuilt: Option<(Verbosity, Box<ThreadView>)>,
        feed: &Feed,
    ) {
        if self.threads.contains_key(&key) {
            return;
        }
        let verbosity = self.verbosity;
        let host = key.0;
        let existing = self.cached.remove(&key);
        let (replica, changed) = merge_outcome(existing, outcome, verbosity);
        if changed {
            if let Some((built_for, view)) = prebuilt
                && built_for == verbosity
            {
                feed.update(Update::Thread { host, thread: view });
            } else {
                publish_thread(feed, host, &replica, verbosity, None);
            }
        }
        self.cache(key, replica, verbosity);
    }
}

/// Emits `Update::Thread` for `replica` laid out at `verbosity`, for a person `back` at it.
pub(super) fn publish_thread(
    feed: &Feed,
    host: DeviceId,
    replica: &Replica,
    verbosity: Verbosity,
    back: Option<&Seen>,
) {
    feed.update(Update::Thread {
        host,
        thread: Box::new(ThreadView::of(replica, verbosity, back)),
    });
}

/// Merges `outcome` onto `existing` cached replica (if any), returning the resulting replica and
/// whether any row, thread, beside, or verbosity change requires publishing `Update::Thread`.
fn merge_outcome(
    existing: Option<CachedReplica>,
    outcome: OpenOutcome,
    verbosity: Verbosity,
) -> (Box<Replica>, bool) {
    match (existing, outcome) {
        (Some(held_cache), OpenOutcome::Delta(snapshot)) => {
            let mut replica = held_cache.replica;
            let changed =
                snapshot_changes(&replica, &snapshot) || held_cache.verbosity != verbosity;
            replica.catch_up(*snapshot);
            (replica, changed)
        }
        (_, OpenOutcome::Full(replica)) => (replica, true),
        (None, OpenOutcome::Delta(snapshot)) => (Box::new(Replica::new(*snapshot)), true),
    }
}

/// Applies events buffered while `open_thread` was in flight onto `replica` in arrival order.
fn replay(replica: &mut Replica, pending: Vec<Event>) {
    for event in pending {
        match event {
            Event::ThreadChanged(changed) => replica.apply(*changed),
            Event::ThreadBeside(told) => replica.beside = told.beside,
            Event::ItemAppended(appended) => {
                let _ = replica.append(&appended);
            }
            _ => {}
        }
    }
}

/// Whether `snapshot` carries any row, thread, or beside change relative to `replica`.
fn snapshot_changes(replica: &Replica, snapshot: &ThreadSnapshot) -> bool {
    !snapshot.runs.is_empty()
        || !snapshot.items.is_empty()
        || !snapshot.requests.is_empty()
        || snapshot.thread != replica.thread
        || snapshot.beside != replica.beside
}
