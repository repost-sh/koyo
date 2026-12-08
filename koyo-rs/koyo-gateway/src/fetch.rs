//! Fetching contents (`docs/hosts.md` 5.2). A record newer than the one held of its key, naming
//! contents this gateway lacks, waits, held by nothing and passed on to no one, while its
//! contents are fetched from a device that sent it: a gateway holds a record only once it has its
//! contents, so whoever sent one has them, unless it took a newer record of the key since and let
//! them go, when the newer record comes too.
//!
//! One fetch runs from each such device at a time, on a thread of its own, over one contents
//! connection (`koyo_gateway_control::contents`), asking for up to [`AHEAD`] contents before the
//! first answer is read, so the host never waits on the next question, and reading the answers
//! in the order asked, each written to a file of its own and checked against its hash; then, a
//! [`BATCH`] of them at a time, they are put in place and the records waiting for them taken as
//! any record is (`gateway::records`), so a first sync of thousands of files saves the records a
//! few times, not once for each. A device that lacks them, or sends other bytes, is no longer
//! asked for them; the record waits for another to send it. A fetch whose connection fails
//! stops, and is tried again every two heartbeats while the control connection to its device is
//! up ([`resume`]). Whatever waits is let go once a newer record of its key is held, or its
//! device is removed.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::net::TcpStream;
use std::sync::Arc;

use koyo_gateway_control::contents::{self, FetchError, ReceiveError};
use koyo_gateway_control::records::PAGE;
use koyo_gateway_control::{DeviceId, Intent, Key, Record, Records, Sha256};

use crate::contents::Whole;
use crate::dialer;
use crate::gateway::Gateway;

/// How many contents a fetch brings before the records waiting for them are taken, together.
const BATCH: usize = PAGE;

/// How many contents a fetch asks for before it reads the first answer: their questions, a few
/// dozen bytes each, all fit what a connection holds unread.
const AHEAD: usize = 16;

/// The records waiting for their contents, and the fetches under way.
#[derive(Default)]
pub struct Pending {
    waiting: BTreeMap<Key, Waiting>,
    /// The keys of the records waiting, by the contents each names.
    named: BTreeMap<Sha256, BTreeSet<Key>>,
    /// The contents being fetched now, from one device each.
    fetching: BTreeSet<Sha256>,
    /// The devices a fetch runs from.
    fetchers: BTreeSet<DeviceId>,
}

struct Waiting {
    record: Record,
    /// The contents it names.
    sha256: Sha256,
    /// The devices that sent it, and haven't said they lack its contents.
    sources: BTreeSet<DeviceId>,
}

impl Pending {
    /// Has `record`, newer than the one held of its key and naming the contents `sha256`, wait
    /// for them, which `from` sent it. True when a fetch from `from` is to start, none running;
    /// it counts as running from now.
    pub fn offer(&mut self, record: Record, sha256: Sha256, from: DeviceId) -> bool {
        match self.waiting.get_mut(record.key()) {
            Some(waiting) if waiting.record == record => {
                waiting.sources.insert(from);
            }
            Some(waiting) if !record.wins_over(&waiting.record) => return false,
            _ => {
                let key = record.key().clone();
                self.unname(&key);
                self.named.entry(sha256).or_default().insert(key.clone());
                let sources = BTreeSet::from([from]);
                let waiting = Waiting { record, sha256, sources };
                self.waiting.insert(key, waiting);
            }
        }
        self.fetchers.insert(from)
    }

    /// The record waiting of `key`, if any.
    pub fn get(&self, key: &Key) -> Option<&Record> {
        self.waiting.get(key).map(|waiting| &waiting.record)
    }

    /// Lets go of every record waiting that `records` holds one as new as, or whose device
    /// `keeps` doesn't keep, and of every source it doesn't keep.
    pub fn settle(&mut self, records: &Records, keeps: &dyn Fn(&DeviceId) -> bool) {
        let named = &mut self.named;
        self.waiting.retain(|key, waiting| {
            waiting.sources.retain(|source| keeps(source));
            let waits = keeps(&waiting.record.device()) && records.is_newer(&waiting.record);
            if !waits {
                forget(named, waiting.sha256, key);
            }
            waits
        });
    }

    /// Takes the key `key` out of the index of the contents it named, if a record of it waits.
    fn unname(&mut self, key: &Key) {
        if let Some(waiting) = self.waiting.get(key) {
            forget(&mut self.named, waiting.sha256, key);
        }
    }

    /// The next contents to fetch from `peer`: named by a record waiting that it sent, and
    /// fetched from no one now. With none, and no answer from `peer` `awaited`, the fetch from
    /// it ends then.
    fn next(&mut self, peer: DeviceId, awaited: bool) -> Option<Sha256> {
        let waiting = &self.waiting;
        let next = (self.named.iter())
            .filter(|(sha256, _)| !self.fetching.contains(sha256))
            .find(|(_, keys)| {
                (keys.iter())
                    .filter_map(|key| waiting.get(key))
                    .any(|waiting| waiting.sources.contains(&peer))
            })
            .map(|(sha256, _)| *sha256);
        match next {
            Some(sha256) => {
                self.fetching.insert(sha256);
            }
            None if !awaited => {
                self.fetchers.remove(&peer);
            }
            None => {}
        }
        next
    }

    /// The contents `sha256` came: the records that wait for them, which wait until they're
    /// held ([`Pending::settle`]).
    pub fn came(&mut self, sha256: Sha256) -> Vec<Record> {
        self.fetching.remove(&sha256);
        self.waiting_for(sha256)
            .map(|waiting| waiting.record.clone())
            .collect()
    }

    /// `peer` lacks the contents `sha256`, or sent other bytes: it's asked for them no more.
    fn lacks(&mut self, peer: DeviceId, sha256: Sha256) {
        self.fetching.remove(&sha256);
        let keys = self.named.get(&sha256).into_iter().flatten();
        for key in keys {
            if let Some(waiting) = self.waiting.get_mut(key) {
                waiting.sources.remove(&peer);
            }
        }
    }

    /// The contents `asked` weren't answered, and are to be fetched again.
    fn unanswered(&mut self, asked: impl IntoIterator<Item = Sha256>) {
        for sha256 in asked {
            self.fetching.remove(&sha256);
        }
    }

    /// The fetch from `peer` stopped, short of the contents `asked`, which are to be fetched
    /// again.
    fn stopped(&mut self, peer: DeviceId, asked: impl IntoIterator<Item = Sha256>) {
        self.unanswered(asked);
        self.fetchers.remove(&peer);
    }

    /// The records waiting for the contents `sha256`.
    fn waiting_for(&self, sha256: Sha256) -> impl Iterator<Item = &Waiting> {
        let keys = self.named.get(&sha256).into_iter().flatten();
        keys.filter_map(|key| self.waiting.get(key))
    }

    /// The devices records wait on that no fetch runs from, of those `up` says are connected;
    /// each counts as running from now.
    fn idle(&mut self, up: &dyn Fn(&DeviceId) -> bool) -> Vec<DeviceId> {
        let idle: BTreeSet<DeviceId> = (self.waiting.values())
            .flat_map(|waiting| waiting.sources.iter().copied())
            .filter(|source| !self.fetchers.contains(source) && up(source))
            .collect();
        self.fetchers.extend(idle.iter().copied());
        idle.into_iter().collect()
    }
}

/// Takes `key` out of the keys `named` holds of the contents `sha256`.
fn forget(named: &mut BTreeMap<Sha256, BTreeSet<Key>>, sha256: Sha256, key: &Key) {
    if let Some(keys) = named.get_mut(&sha256) {
        keys.remove(key);
        if keys.is_empty() {
            named.remove(&sha256);
        }
    }
}

impl Gateway {
    fn next_fetch(&self, peer: DeviceId, awaited: bool) -> Option<Sha256> {
        self.held_pending(|pending| pending.next(peer, awaited))
    }

    fn fetch_lacks(&self, peer: DeviceId, sha256: Sha256) {
        self.held_pending(|pending| pending.lacks(peer, sha256));
    }

    fn fetch_unanswered(&self, asked: impl IntoIterator<Item = Sha256>) {
        self.held_pending(|pending| pending.unanswered(asked));
    }

    fn fetch_stopped(&self, peer: DeviceId, asked: impl IntoIterator<Item = Sha256>) {
        self.held_pending(|pending| pending.stopped(peer, asked));
    }
}

/// Starts fetching from `peer`, which counts as fetched from already.
pub fn start(gateway: &Arc<Gateway>, peer: DeviceId) {
    let fetching = Arc::clone(gateway);
    if let Err(error) = koyo_daemon::spawn("gateway-fetch", move || run(&fetching, peer)) {
        log::error!("couldn't start fetching from {peer}: {error}");
        gateway.fetch_stopped(peer, []);
    }
}

/// Starts fetching again from every device records wait on whose control connection is up and
/// that no fetch runs from.
pub fn resume(gateway: &Arc<Gateway>) {
    let idle = gateway.held_pending(|pending| pending.idle(&|peer| gateway.links.is_up(peer)));
    for peer in idle {
        start(gateway, peer);
    }
}

/// How fetching on one contents connection ended.
enum Ended {
    /// Nothing is left to fetch from its device.
    Done,
    /// Its device sent other bytes than those asked for, so what comes after them on it is no
    /// answer: whatever is left is fetched on another.
    Astray,
    /// It failed.
    Failed,
}

/// Fetches from `peer` every contents it has that records wait on and no one else is fetching,
/// on one connection, until none is left or the connection fails, taking the records waiting
/// for them a [`BATCH`] at a time, and those of whatever came when it ends.
fn run(gateway: &Arc<Gateway>, peer: DeviceId) {
    let mut came = Vec::new();
    while let Some(first) = gateway.next_fetch(peer, false) {
        let stream = match dialer::reach(gateway, peer, Intent::Contents) {
            Ok(stream) => stream,
            Err(failure) => {
                log::info!("couldn't reach {peer} for contents: {failure}");
                gateway.fetch_stopped(peer, [first]);
                break;
            }
        };
        match fetch_on(gateway, peer, &stream, first, &mut came) {
            Ended::Astray => {}
            Ended::Done | Ended::Failed => break,
        }
    }
    arrived(gateway, peer, came);
}

/// Fetches from `peer` on `stream`, `first` first, into `came`: asks for up to [`AHEAD`]
/// contents before it reads the first answer, and for the next as each answer is read, taking
/// the records waiting for those that came a [`BATCH`] at a time.
fn fetch_on(
    gateway: &Arc<Gateway>,
    peer: DeviceId,
    stream: &TcpStream,
    first: Sha256,
    came: &mut Vec<(Sha256, Whole)>,
) -> Ended {
    let mut asked = VecDeque::new();
    let mut ask = Some(first);
    loop {
        while let Some(sha256) = ask {
            if let Err(error) = contents::want(stream, sha256) {
                log::info!("asking {peer} for the contents {sha256} failed: {error}");
                gateway.fetch_stopped(peer, asked.into_iter().chain([sha256]));
                return Ended::Failed;
            }
            asked.push_back(sha256);
            ask = (asked.len() < AHEAD)
                .then(|| gateway.next_fetch(peer, true))
                .flatten();
        }
        let Some(sha256) = asked.pop_front() else {
            return Ended::Done;
        };
        match fetch(gateway, peer, stream, sha256) {
            Ok(whole) => came.push((sha256, whole)),
            Err(FetchError::Lacks) => {
                log::info!("{peer} lacks the contents {sha256}");
                gateway.fetch_lacks(peer, sha256);
            }
            Err(error @ (FetchError::Mismatch(_) | FetchError::Receive(ReceiveError::Overlong))) => {
                log::warn!("{peer} sent other contents than {sha256}: {error}");
                gateway.fetch_lacks(peer, sha256);
                gateway.fetch_unanswered(asked);
                return Ended::Astray;
            }
            Err(error) => {
                log::info!("fetching {sha256} from {peer} stopped: {error}");
                gateway.fetch_stopped(peer, asked.into_iter().chain([sha256]));
                return Ended::Failed;
            }
        }
        if came.len() == BATCH {
            arrived(gateway, peer, std::mem::take(came));
        }
        ask = gateway.next_fetch(peer, !asked.is_empty());
    }
}

/// Takes the records waiting for the contents that `came` from `peer`, together.
fn arrived(gateway: &Arc<Gateway>, peer: DeviceId, came: Vec<(Sha256, Whole)>) {
    if came.is_empty() {
        return;
    }
    log::info!("fetched {} contents from {peer}", came.len());
    if let Err(error) = gateway.arrived(peer, came) {
        log::error!("couldn't keep the contents fetched from {peer}: {error}");
    }
}

/// Reads the answer of `peer` on `stream` to the question for the contents `sha256`, the first
/// not yet answered, into a file of their own: them, whole.
fn fetch(
    gateway: &Arc<Gateway>,
    peer: DeviceId,
    stream: &TcpStream,
    sha256: Sha256,
) -> Result<Whole, FetchError> {
    let mut temp = gateway
        .contents
        .temp()
        .map_err(|error| FetchError::Receive(ReceiveError::Write(error)))?;
    let size = contents::answer(stream, sha256, &mut temp.file)?;
    log::debug!("fetched the contents {sha256} from {peer}, {size} bytes");
    temp.whole()
        .map_err(|error| FetchError::Receive(ReceiveError::Write(error)))
}
