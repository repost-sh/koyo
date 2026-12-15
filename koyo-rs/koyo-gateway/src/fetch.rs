//! Fetching contents (`docs/hosts.md` 5.2). A record newer than the one held of its key, naming
//! contents this gateway lacks, waits, held by nothing and passed on to no one, while its
//! contents are fetched from a device that sent it: a gateway holds a record only once it has its
//! contents, so whoever sent one has them, unless it took a newer record of the key since and let
//! them go, when the newer record comes too.
//!
//! One fetch runs from each such device at a time, on a thread of its own, over this gateway's
//! connection to it (`front::out`), each contents a `PoolService.ReadContents` of its own: up to
//! [`AHEAD`] are asked for before the first answer is read, so the host never waits on the next
//! question, and the answers are read in the order asked, each written to a file of its own and
//! checked against its hash; then, a [`BATCH`] of them at a time, they are put in place and the
//! records waiting for them taken as any record is (`gateway::records`), so a first sync of
//! thousands of files saves the records a few times, not once for each. A device that lacks them,
//! or sends other bytes, is no longer asked for them; the record waits for another to send it. A
//! fetch whose connection fails stops, and is tried again every [`RESUME_EVERY`] while the
//! connection to its device is up ([`resume`]). Whatever waits is let go once a newer record of
//! its key is held, or its device is removed.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use koyo_gateway_control::records::PAGE;
use koyo_gateway_control::{DeviceId, Key, Record, Records, Sha256};
use koyo_proto::pool::v1 as pb;
use koyo_proto::pool::v1::pool_service_client::PoolServiceClient;
use tokio::runtime::Runtime;
use tokio::task::JoinHandle;
use tonic::transport::Channel;
use tonic::{Code, Status, Streaming};

use crate::contents::{self, Whole};
use crate::gateway::Gateway;

/// How often a fetch that stopped is tried again while the connection to its device is up.
pub const RESUME_EVERY: Duration = Duration::from_secs(10);

/// How many contents a fetch brings before the records waiting for them are taken, together.
const BATCH: usize = PAGE;

/// How many contents a fetch asks for before it reads the first answer: the first pieces of each
/// come while the first is read.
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

    /// The fetch from `peer` stopped, short of the contents `asked`, which are to be fetched
    /// again.
    fn stopped(&mut self, peer: DeviceId, asked: impl IntoIterator<Item = Sha256>) {
        for sha256 in asked {
            self.fetching.remove(&sha256);
        }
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

/// Starts fetching again from every device records wait on whose connection is up and that no
/// fetch runs from.
pub fn resume(gateway: &Arc<Gateway>) {
    let idle = gateway.held_pending(|pending| pending.idle(&|peer| gateway.out.is_up(peer)));
    for peer in idle {
        start(gateway, peer);
    }
}

/// Why contents asked for didn't come.
enum Missed {
    /// The device lacks them, or sent other bytes than those asked for.
    Lacks(String),
    /// The call failed: the connection to the device went, or the device failed at its part.
    Failed(String),
}

/// A question for contents, answered on the runtime: their stream.
type Asking = JoinHandle<Result<Streaming<pb::ReadContentsResponse>, Status>>;

/// Fetches from `peer` every contents it has that records wait on and no one else is fetching,
/// until none is left or a call fails, taking the records waiting for them a [`BATCH`] at a time,
/// and those of whatever came when it ends.
fn run(gateway: &Arc<Gateway>, peer: DeviceId) {
    let runtime = match koyo_rpc::runtime() {
        Ok(runtime) => runtime,
        Err(error) => {
            log::error!("couldn't fetch from {peer}: {error}");
            return gateway.fetch_stopped(peer, []);
        }
    };
    let channel = match runtime.block_on(gateway.out.channel(gateway, peer)) {
        Ok((channel, _)) => channel,
        Err(failure) => {
            log::info!("couldn't reach {peer} for contents: {failure}");
            return gateway.fetch_stopped(peer, []);
        }
    };
    let mut came = Vec::new();
    fetch_on(gateway, (runtime, &channel), peer, &mut came);
    arrived(gateway, peer, came);
}

/// Fetches from `peer` on `channel`, on `runtime`, into `came`: asks for up to [`AHEAD`]
/// contents before it reads the first answer, and for the next as each answer is read, taking the
/// records waiting for those that came a [`BATCH`] at a time.
fn fetch_on(
    gateway: &Arc<Gateway>,
    (runtime, channel): (&Runtime, &Channel),
    peer: DeviceId,
    came: &mut Vec<(Sha256, Whole)>,
) {
    let client = PoolServiceClient::new(channel.clone());
    let mut asked: VecDeque<(Sha256, Asking)> = VecDeque::new();
    loop {
        while asked.len() < AHEAD {
            let Some(sha256) = gateway.next_fetch(peer, !asked.is_empty()) else {
                break;
            };
            let mut client = client.clone();
            let question = pb::ReadContentsRequest {
                sha256: sha256.as_bytes().to_vec().into(),
            };
            let asking = runtime.spawn(async move {
                client.read_contents(question).await.map(tonic::Response::into_inner)
            });
            asked.push_back((sha256, asking));
        }
        let Some((sha256, asking)) = asked.pop_front() else {
            return;
        };
        match fetch(gateway, runtime, sha256, asking) {
            Ok(whole) => came.push((sha256, whole)),
            Err(Missed::Lacks(why)) => {
                log::info!("{peer} lacks the contents {sha256}: {why}");
                gateway.fetch_lacks(peer, sha256);
            }
            Err(Missed::Failed(why)) => {
                log::info!("fetching {sha256} from {peer} stopped: {why}");
                for (_, asking) in &asked {
                    asking.abort();
                }
                let unanswered = asked.into_iter().map(|(sha256, _)| sha256);
                gateway.fetch_stopped(peer, unanswered.chain([sha256]));
                return;
            }
        }
        if came.len() == BATCH {
            arrived(gateway, peer, std::mem::take(came));
        }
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

/// Reads the answer `asking` brings to the question for the contents `sha256`, on `runtime`,
/// into a file of their own: them, whole, as their hash says.
fn fetch(
    gateway: &Gateway,
    runtime: &Runtime,
    sha256: Sha256,
    asking: Asking,
) -> Result<Whole, Missed> {
    let failed = |status: &Status| match status.code() {
        Code::NotFound => Missed::Lacks(status.message().to_owned()),
        _ => Missed::Failed(status.message().to_owned()),
    };
    let mut answer = (runtime.block_on(asking))
        .map_err(|error| Missed::Failed(error.to_string()))?
        .map_err(|status| failed(&status))?;
    let mut next = || -> Result<Option<pb::read_contents_response::Kind>, Missed> {
        let message = runtime.block_on(answer.message()).map_err(|status| failed(&status))?;
        Ok(message.and_then(|message| message.kind))
    };
    let Some(pb::read_contents_response::Kind::Size(size)) = next()? else {
        return Err(Missed::Lacks("its answer didn't start with their size".to_owned()));
    };
    let mut missed = None;
    let taken = contents::take(gateway, size, || match next() {
        Ok(Some(pb::read_contents_response::Kind::Piece(piece))) => Ok(Some(piece)),
        Ok(Some(pb::read_contents_response::Kind::Size(_))) => {
            Err("a second size came among the pieces".to_owned())
        }
        Ok(None) => Ok(None),
        Err(failure) => {
            missed = Some(failure);
            Err("the call failed".to_owned())
        }
    });
    if let Some(failure) = missed {
        return Err(failure);
    }
    let (whole, hashed) = taken.map_err(Missed::Lacks)?;
    if hashed != sha256 {
        return Err(Missed::Lacks(format!("it sent other contents, {hashed}")));
    }
    log::debug!("fetched the contents {sha256}, {size} bytes");
    Ok(whole)
}
