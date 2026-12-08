//! Fetching contents (`docs/hosts.md` 5.2). A record newer than the one held of its key, naming
//! contents this gateway lacks, waits, held by nothing and passed on to no one, while its
//! contents are fetched from a device that sent it: a gateway holds a record only once it has its
//! contents, so whoever sent one has them, unless it took a newer record of the key since and let
//! them go, when the newer record comes too.
//!
//! One fetch runs from each such device at a time, on a thread of its own, over one contents
//! connection (`koyo_gateway_control::contents`), the contents one after another, each written
//! to a file of its own and checked against its hash; then, a [`BATCH`] of them at a time, they
//! are put in place and the records waiting for them taken as any record is
//! (`gateway::records`), so a first sync of thousands of files saves the records a few times,
//! not once for each. A device that lacks them, or
//! sends other bytes, is no longer asked for them; the record waits for another to send it. A
//! fetch whose connection fails stops, and is tried again every two heartbeats while the control
//! connection to its device is up ([`resume`]). Whatever waits is let go once a newer record of
//! its key is held, or its device is removed.

use std::collections::{BTreeMap, BTreeSet};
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

/// The records waiting for their contents, and the fetches under way.
#[derive(Default)]
pub struct Pending {
    waiting: BTreeMap<Key, Waiting>,
    /// The contents being fetched now, from one device each.
    fetching: BTreeSet<Sha256>,
    /// The devices a fetch runs from.
    fetchers: BTreeSet<DeviceId>,
}

struct Waiting {
    record: Record,
    /// The devices that sent it, and haven't said they lack its contents.
    sources: BTreeSet<DeviceId>,
}

impl Pending {
    /// Has `record`, newer than the one held of its key, wait for its contents, which `from`
    /// sent it. True when a fetch from `from` is to start, none running; it counts as running
    /// from now.
    pub fn offer(&mut self, record: Record, from: DeviceId) -> bool {
        match self.waiting.get_mut(record.key()) {
            Some(waiting) if waiting.record == record => {
                waiting.sources.insert(from);
            }
            Some(waiting) if !record.wins_over(&waiting.record) => return false,
            _ => {
                let key = record.key().clone();
                let sources = BTreeSet::from([from]);
                self.waiting.insert(key, Waiting { record, sources });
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
        self.waiting.retain(|_, waiting| {
            waiting.sources.retain(|source| keeps(source));
            keeps(&waiting.record.device()) && records.is_newer(&waiting.record)
        });
    }

    /// The next contents to fetch from `peer`: named by a record waiting that it sent, and
    /// fetched from no one now. `None` when there are none, and no fetch from `peer` runs then.
    fn next(&mut self, peer: DeviceId) -> Option<Sha256> {
        let next = (self.waiting.values())
            .filter(|waiting| waiting.sources.contains(&peer))
            .filter_map(|waiting| waiting.record.value().contents())
            .find(|sha256| !self.fetching.contains(sha256));
        match next {
            Some(sha256) => {
                self.fetching.insert(sha256);
            }
            None => {
                self.fetchers.remove(&peer);
            }
        }
        next
    }

    /// The contents `sha256` came: the records that wait for them, which wait until they're
    /// held ([`Pending::settle`]).
    pub fn came(&mut self, sha256: Sha256) -> Vec<Record> {
        self.fetching.remove(&sha256);
        (self.waiting.values())
            .filter(|waiting| waiting.record.value().contents() == Some(sha256))
            .map(|waiting| waiting.record.clone())
            .collect()
    }

    /// `peer` lacks the contents `sha256`, or sent other bytes: it's asked for them no more.
    fn lacks(&mut self, peer: DeviceId, sha256: Sha256) {
        self.fetching.remove(&sha256);
        for waiting in self.waiting.values_mut() {
            if waiting.record.value().contents() == Some(sha256) {
                waiting.sources.remove(&peer);
            }
        }
    }

    /// The fetch from `peer` stopped, short of the contents `sha256` if it was fetching them,
    /// which are to be fetched again.
    fn stopped(&mut self, peer: DeviceId, sha256: Option<Sha256>) {
        if let Some(sha256) = sha256 {
            self.fetching.remove(&sha256);
        }
        self.fetchers.remove(&peer);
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

impl Gateway {
    fn next_fetch(&self, peer: DeviceId) -> Option<Sha256> {
        self.held_pending(|pending| pending.next(peer))
    }

    fn fetch_lacks(&self, peer: DeviceId, sha256: Sha256) {
        self.held_pending(|pending| pending.lacks(peer, sha256));
    }

    fn fetch_stopped(&self, peer: DeviceId, sha256: Option<Sha256>) {
        self.held_pending(|pending| pending.stopped(peer, sha256));
    }
}

/// Starts fetching from `peer`, which counts as fetched from already.
pub fn start(gateway: &Arc<Gateway>, peer: DeviceId) {
    let fetching = Arc::clone(gateway);
    let spawned = std::thread::Builder::new()
        .name("gateway-fetch".into())
        .spawn(move || run(&fetching, peer));
    if let Err(error) = spawned {
        log::error!("couldn't start fetching from {peer}: {error}");
        gateway.fetch_stopped(peer, None);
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

/// Fetches from `peer` every contents it has that records wait on and no one else is fetching,
/// on one connection, until none is left or the connection fails, taking the records waiting
/// for them a [`BATCH`] at a time, and those of whatever came when it ends.
fn run(gateway: &Arc<Gateway>, peer: DeviceId) {
    let mut wire: Option<TcpStream> = None;
    let mut came = Vec::new();
    while let Some(sha256) = gateway.next_fetch(peer) {
        if came.len() == BATCH {
            arrived(gateway, peer, std::mem::take(&mut came));
        }
        let stream = match wire.take() {
            Some(stream) => stream,
            None => match dialer::reach(gateway, peer, Intent::Contents) {
                Ok(stream) => stream,
                Err(failure) => {
                    log::info!("couldn't reach {peer} for contents: {failure}");
                    gateway.fetch_stopped(peer, Some(sha256));
                    break;
                }
            },
        };
        match fetch(gateway, peer, &stream, sha256) {
            Ok(whole) => {
                came.push((sha256, whole));
                wire = Some(stream);
            }
            Err(FetchError::Lacks) => {
                log::info!("{peer} lacks the contents {sha256}");
                gateway.fetch_lacks(peer, sha256);
                wire = Some(stream);
            }
            Err(error @ (FetchError::Mismatch(_) | FetchError::Receive(ReceiveError::Overlong))) => {
                log::warn!("{peer} sent other contents than {sha256}: {error}");
                gateway.fetch_lacks(peer, sha256);
            }
            Err(error) => {
                log::info!("fetching {sha256} from {peer} stopped: {error}");
                gateway.fetch_stopped(peer, Some(sha256));
                break;
            }
        }
    }
    arrived(gateway, peer, came);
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

/// Fetches the contents `sha256` from `peer` on `stream` into a file of their own: them, whole.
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
    let size = contents::fetch(stream, sha256, &mut temp.file)?;
    log::debug!("fetched the contents {sha256} from {peer}, {size} bytes");
    temp.whole()
        .map_err(|error| FetchError::Receive(ReceiveError::Write(error)))
}
