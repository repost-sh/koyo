//! The gateway's state, shared by its threads and its tasks: its key and the identity it proves
//! it by, its copy of the pool and of the pool's records, the contents they name, the code it
//! shows and the devices its codes admitted, its connections with other devices both ways
//! (`front`), its containers' doors (`doors`), where it listens, the count of its own joins with
//! a code, and the option to stay awake. The pool and the records are held under one lock, so a
//! record is taken only from a device the pool holds as it's taken, and a connection is kept only
//! for a key the pool holds as a member as it's kept.
//!
//! Every change to the pool goes through `Gateway::change` (`pool`), every change to the
//! records through `Gateway::change_records` (`records`): each takes in only what its own
//! device signed, saves the copy and only then holds it, acts on it, and passes the change on to
//! every exchange. Every change to what [`Gateway::snapshot`] reads nudges the feed; every change
//! to the records is told the local clients following them.
//!
//! What the gateway may do to the machine beyond its network, keep a Mac awake and update this
//! host, it's given ([`Machine`]).

mod pool;
mod records;

pub use records::{Over, Writing};

#[cfg(test)]
mod in_process;

use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use koyo_gateway_control::{Description, DeviceId, Entry, KeyPair, Pool, Records, Signer as _, System};
use koyo_pool_api::failure::{ErrorCode, Failure};
use koyo_pool_api::local::{Admitted, Code, CodeId, Listening, Member, Snapshot, Status};
use koyo_rpc::tls::Identity;
use parking_lot::Mutex;
use tokio::sync::Notify;

use crate::awake::StayAwake;
use crate::codes::Codes;
use crate::config::Config;
use crate::contents::Store;
use crate::doors::Doors;
use crate::feed::Feed;
use crate::fetch::Pending;
use crate::following::Following;
use crate::front::out::Out;
use crate::front::peers::{Peers, Queued};
use crate::net::Network;
use crate::updating::Updater;

/// What the daemon's main loop hears of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// The system's interfaces may have changed.
    NetworkChanged,
    Stop,
    /// This device was removed from the pool: its key and pool are gone.
    Removed,
}

/// What the gateway keeps in its folder, as it was loaded: the pool, the records of the pool's
/// members and the contents they name.
pub struct Kept {
    pub pool: Pool,
    pub records: Records,
    pub contents: Store,
}

/// What the gateway may do to the machine it runs on, beyond its network.
pub struct Machine {
    /// The option to stay awake while plugged in, where the system has one (`awake`).
    pub stay_awake: Option<Arc<StayAwake>>,
    /// What updates this host when a member asks; `None` where it doesn't update itself.
    pub updater: Option<Box<dyn Updater>>,
}

pub struct Gateway {
    pub config: Config,
    /// The TCP port it listens on, as its settings say.
    pub port: u16,
    pub key: KeyPair,
    /// The certificate of its key it proves its key by in every handshake, made as it started.
    pub identity: Identity,
    /// The network it listens on, hears callers from and calls the pool's hosts over; none
    /// while remote access is off here, when it does none of these.
    pub network: Option<Box<dyn Network>>,
    /// Its connections with other devices: those that called its front door, and the exchanges
    /// on them and on its own.
    pub peers: Peers,
    /// Its own connections to the pool's hosts.
    pub out: Out,
    /// The doors of this machine's containers.
    pub doors: Doors,
    pub feed: Feed,
    /// The contents the records name.
    pub contents: Store,
    /// The local clients following records.
    pub following: Following,
    pub machine: Machine,
    /// Whether an update is under way: one at a time.
    pub updating: Arc<AtomicBool>,
    held: Mutex<Held>,
    /// What this device last said of itself.
    own: Mutex<Entry>,
    codes: Mutex<Codes>,
    listening: Mutex<Listening>,
    events: Sender<Event>,
}

/// The pool, the records and what's known along with them, under one lock.
#[derive(Default)]
struct Held {
    pool: Pool,
    /// The records of the pool's members, each with its contents here.
    records: Records,
    /// The records newer than those held whose contents are being fetched (`fetch`).
    pending: Pending,
    /// How many times this device joined a pool with a code since the gateway started
    /// ([`Snapshot::joins`]), so no snapshot shows the pool a join merged in under the count
    /// before it.
    joins: u64,
    /// The device each code this gateway showed admitted, and when the code's lifetime ends
    /// ([`Snapshot::admitted`]), held with the pool so no snapshot names a device it doesn't
    /// list.
    admitted: Vec<(Admitted, Instant)>,
}

impl Gateway {
    pub fn new(
        config: Config,
        port: u16,
        (key, identity): (KeyPair, Identity),
        network: Option<Box<dyn Network>>,
        kept: Kept,
        machine: Machine,
        events: Sender<Event>,
    ) -> Arc<Gateway> {
        let Kept {
            pool,
            records,
            contents,
        } = kept;
        let own = pool.entry(&key.device()).cloned().unwrap_or_else(|| {
            let description = Description {
                name: config.name.clone(),
                address: None,
                system: System::THIS,
                build: config.build.clone(),
            };
            Entry::renewed(&key, description, None)
        });
        let listening = match network {
            Some(_) => Listening::Absent,
            None => Listening::Off,
        };
        Arc::new(Gateway {
            config,
            port,
            key,
            identity,
            network,
            peers: Peers::default(),
            out: Out::default(),
            doors: Doors::default(),
            feed: Feed::default(),
            contents,
            following: Following::default(),
            machine,
            updating: Arc::default(),
            held: Mutex::new(Held {
                pool,
                records,
                ..Held::default()
            }),
            own: Mutex::new(own),
            codes: Mutex::default(),
            listening: Mutex::new(listening),
            events,
        })
    }

    pub fn device(&self) -> DeviceId {
        self.key.device()
    }

    pub fn pool(&self) -> Pool {
        self.held.lock().pool.clone()
    }

    /// Whether the pool lists `device` as a member.
    pub fn is_member(&self, device: &DeviceId) -> bool {
        self.held.lock().pool.is_member(device)
    }

    /// Whether the pool removed `device`, whose handshakes are refused from then on.
    pub fn is_removed(&self, device: &DeviceId) -> bool {
        self.held.lock().pool.is_removed(device)
    }

    pub fn send(&self, event: Event) {
        let _ = self.events.send(event);
    }

    pub fn status(&self) -> Status {
        Status {
            device: self.device(),
            name: self.config.name.to_string(),
            listening: self.listening.lock().clone(),
            stay_awake: self.machine.stay_awake.as_deref().map(StayAwake::on),
        }
    }

    pub fn set_listening(&self, listening: Listening) {
        *self.listening.lock() = listening;
        self.feed.changed();
    }

    pub fn is_listening(&self) -> bool {
        matches!(*self.listening.lock(), Listening::At(_))
    }

    pub fn members(&self) -> Vec<Member> {
        self.members_of(&self.held.lock())
    }

    /// The members of the pool `held`, read under its lock.
    fn members_of(&self, held: &Held) -> Vec<Member> {
        let me = self.device();
        held.pool
            .members()
            .map(|(device, entry)| Member {
                device: *device,
                name: entry.name().to_string(),
                address: entry.address(),
                system: entry.system(),
                build: entry.build().clone(),
                connected: self.peers.is_connected(device) || self.out.is_up(device),
                this_device: *device == me,
            })
            .collect()
    }

    /// The state as a whole, as the feed sends it: the members, the count of this device's
    /// joins, the members its codes admitted while each code's lifetime lasts, read under one
    /// lock of the pool, and the code it shows.
    pub fn snapshot(&self) -> Snapshot {
        let status = self.status();
        let now = Instant::now();
        let code = self.codes.lock().shows(now);
        let held = self.held.lock();
        let admitted = (held.admitted.iter())
            .filter(|(admitted, until)| now < *until && held.pool.is_member(&admitted.device))
            .map(|(admitted, _)| *admitted)
            .collect();
        Snapshot {
            status,
            members: self.members_of(&held),
            joins: held.joins,
            admitted,
            code,
        }
    }

    /// Whether a caller from `ip`, or an entry saying it listens there, is on its network: none
    /// is while it's on none.
    pub fn admits(&self, ip: IpAddr) -> bool {
        (self.network.as_ref()).is_some_and(|network| network.admits(ip))
    }

    /// Switches the option to stay awake while plugged in, where the system has one, while the
    /// gateway is on a network: a sleeping Mac is off it all the same.
    pub fn set_stay_awake(&self, on: bool) -> Result<(), Failure> {
        self.network.as_ref().ok_or_else(off)?;
        self.machine
            .stay_awake
            .as_deref()
            .ok_or_else(|| {
                Failure::new(
                    ErrorCode::NoStayAwake,
                    "Staying awake while plugged in is an option of a Mac's.",
                )
            })?
            .set(on)?;
        self.feed.changed();
        Ok(())
    }

    /// A code for this gateway's address, good for `lifetime`, which ends the one shown before:
    /// a gateway shows one at a time.
    pub fn mint(&self, lifetime: Duration) -> Result<Code, Failure> {
        let address = match &*self.listening.lock() {
            Listening::At(addresses) => addresses.first().copied(),
            Listening::Absent => None,
            Listening::Failed(detail) => {
                return Err(Failure::new(
                    ErrorCode::NoNetwork,
                    format!("This gateway listens nowhere: {detail}"),
                ));
            }
            Listening::Off => return Err(off()),
        }
        .ok_or_else(no_network)?;
        let (id, secret) = self
            .codes
            .lock()
            .mint(lifetime, Instant::now())
            .map_err(|error| Failure::new(ErrorCode::Internal, error.to_string()))?;
        self.feed.changed();
        Ok(Code {
            id,
            address,
            secret,
            lifetime,
        })
    }

    /// Keeps the connection `cut` ends as one of `device`'s while `device` is a member, checked
    /// under the pool's lock: a removal either finds it and ends it or comes first and keeps it
    /// out. Its number, to forget it by; `None` when it isn't kept, its caller a stranger.
    pub fn enlist(&self, device: DeviceId, cut: &Arc<Notify>) -> Option<u64> {
        let kept = {
            let held = self.held.lock();
            held.pool
                .is_member(&device)
                .then(|| self.peers.enlist(device, Arc::clone(cut)))
        };
        if kept.is_some() {
            self.feed.changed();
        }
        kept
    }

    /// The connection `id` of `device`'s ended.
    pub fn unlist(&self, device: DeviceId, id: u64) {
        self.peers.unlist(&device, id);
        self.feed.changed();
    }

    /// Keeps an exchange with `peer` while it is a member, as [`Gateway::enlist`] does: its
    /// number and what is queued for it from now on; `None` when `peer` isn't a member.
    pub fn exchange_with(&self, peer: DeviceId, keeps_records: bool) -> Option<(u64, Queued)> {
        let held = self.held.lock();
        held.pool
            .is_member(&peer)
            .then(|| self.peers.exchange(peer, keeps_records))
    }

    /// The code shown now, if it lives and still takes tries from `source`: one try, counted
    /// now, and the code's id and secret.
    pub fn try_code(&self, source: IpAddr) -> Option<(CodeId, koyo_gateway_control::Secret)> {
        let tried = self.codes.lock().start_try(source, Instant::now());
        if tried.is_some() {
            self.feed.changed();
        }
        tried
    }

    /// How the try of code `id` ended: `right` when its joiner proved it, which spends the code.
    /// When the code it spent ends its lifetime, if it did.
    pub fn tried(&self, id: CodeId, right: bool) -> Option<Instant> {
        let spent = self.codes.lock().tried(id, right);
        self.feed.changed();
        spent
    }
}

/// The failure of what a gateway on no network doesn't do.
pub fn off() -> Failure {
    Failure::new(ErrorCode::Off, "Remote access is off here.")
}

/// The failure of what a gateway that listens on no interface doesn't do: Tailscale's isn't
/// there.
pub fn no_network() -> Failure {
    Failure::new(ErrorCode::NoNetwork, "Tailscale isn't running here.")
}
