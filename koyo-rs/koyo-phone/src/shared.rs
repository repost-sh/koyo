//! The phone's state, shared by its threads: its key and its word on itself, the last pool it
//! read and whether it was removed, which hosts differ from what it knows of them, and its
//! control connections. Every change to the pool goes through [`Shared::merge`], which takes in an
//! entry only where its own device signed it, keeps the pool in the folder, closes the connection
//! to a host removed, calls a host it hears of, and nudges the feed; joining with a code goes
//! through [`Shared::joined`], which does the same with the joined pool in place of the one held,
//! under a new count of this phone's joins.
//! A phone holds no copy of the pool to merge with the hosts' (`docs/remote.md` 4): it sends them
//! nothing of it, and takes in what they admitted, the address of an entry included.

use std::collections::HashMap;
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, select};
use koyo_gateway_wire::{
    Admission, Behind, DeviceId, Entry, KeyPair, Name, Pool, Signer as _, System, kept,
};
use koyo_workspace_api::words::Named;
use parking_lot::Mutex;

use crate::chats;
use crate::error::PhoneError;
use crate::feed::Feed;
use crate::links::{self, Link, Links};
use crate::lists::{self, Lists};
use crate::macs::Macs;
use crate::phone::Config;
use crate::saved;
use crate::services::Hosts;
use crate::state::{Device, DeviceState, State};
use crate::terminals::Terminals;

pub struct Shared {
    pub key: KeyPair,
    pub config: Config,
    /// What this phone says of itself in every hello: its name, and no address.
    pub own: Entry,
    held: Mutex<Held>,
    pub links: Links,
    /// The hosts' service clients made so far, and how their services stand.
    pub reached: Hosts,
    /// The threads the app opened.
    pub chats_open: chats::Open,
    /// The terminals the app attached.
    pub terminals_open: Terminals,
    /// What's followed of each host's lists.
    pub lists: Lists,
    /// What's followed of the pool's Macs.
    pub macs: Macs,
    pub feed: Feed,
    stopped: AtomicBool,
    /// Never sent on: it disconnects once the phone is dropped, which ends every wait on it.
    pub stop: Receiver<()>,
}

/// The pool as last read, whether this phone was removed from it, and how many times it joined
/// a pool with a code since it started, raised as the joined pool takes the held one's place.
struct Held {
    pool: Pool,
    removed: bool,
    joins: u64,
    /// The hosts a call found differ from what this phone knows of them, and how, so a host
    /// removed takes its entry with it.
    differs: HashMap<DeviceId, Differs>,
}

/// How a host that answered a call differs from the member this phone knows: what keeps the
/// two apart though the network is fine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Differs {
    /// It speaks another wire number: which side is behind, and the release it needs.
    Wire(Behind),
    /// It proved another key: it was set up again, a new device.
    Key,
}

impl Shared {
    pub fn new(
        key: KeyPair,
        config: Config,
        own: Entry,
        pool: Pool,
        stop: Receiver<()>,
    ) -> Arc<Shared> {
        Arc::new(Shared {
            key,
            config,
            own,
            held: Mutex::new(Held {
                pool,
                removed: false,
                joins: 0,
                differs: HashMap::new(),
            }),
            links: Links::default(),
            reached: Hosts::default(),
            chats_open: chats::Open::default(),
            terminals_open: Terminals::default(),
            lists: Lists::default(),
            macs: Macs::default(),
            feed: Feed::default(),
            stopped: AtomicBool::new(false),
            stop,
        })
    }

    pub fn device(&self) -> DeviceId {
        self.key.device()
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    /// Stops for good: nothing is taken in or kept from now on, and every connection closes.
    /// Stopped under the pool's lock, so a connection being kept either is closed here or sees
    /// the phone stopped.
    pub fn stop(&self) {
        {
            let _held = self.held.lock();
            self.stopped.store(true, Ordering::Release);
        }
        self.links.close_all();
    }

    /// Waits `wait`, or until `wake` says to go on at once; false once the phone stops.
    pub fn pause(&self, wait: Duration, wake: &Receiver<()>) -> bool {
        select! {
            recv(self.stop) -> _ => {},
            recv(wake) -> _ => {},
            default(wait) => {},
        }
        !self.is_stopped()
    }

    pub fn state(&self) -> State {
        let me = self.device();
        let held = self.held.lock();
        if held.removed {
            return State::Removed;
        }
        if !held.pool.is_member(&me) {
            return State::Alone;
        }
        let devices = held
            .pool
            .members()
            .map(|(device, entry)| Device {
                key: *device,
                name: entry.name().clone(),
                address: entry.address(),
                state: if *device == me {
                    DeviceState::ThisDevice
                } else if entry.address().is_none() {
                    DeviceState::NotAHost
                } else if self.links.is_up(device) {
                    DeviceState::Connected
                } else if self.links.is_reconnecting(device) {
                    DeviceState::Reconnecting
                } else {
                    match held.differs.get(device) {
                        Some(Differs::Wire(behind)) => DeviceState::Behind(behind.clone()),
                        Some(Differs::Key) => DeviceState::SetUpAgain,
                        None => DeviceState::Offline,
                    }
                },
                services: self.reached.stand(device),
            })
            .collect();
        State::Member {
            devices,
            joins: held.joins,
        }
    }

    /// The pool's hosts but this phone: the members that listen somewhere.
    pub fn hosts(&self) -> Vec<DeviceId> {
        let me = self.device();
        let held = self.held.lock();
        held.pool
            .members()
            .filter(|(device, entry)| **device != me && entry.address().is_some())
            .map(|(device, _)| *device)
            .collect()
    }

    pub fn is_host(&self, device: DeviceId) -> bool {
        device != self.device()
            && self
                .held
                .lock()
                .pool
                .member(&device)
                .is_some_and(|entry| entry.address().is_some())
    }

    /// Whether `device` is a Mac, whose app holds layouts: a member that says it runs macOS.
    pub fn is_mac(&self, device: DeviceId) -> bool {
        let held = self.held.lock();
        let entry = held.pool.member(&device);
        entry.is_some_and(|entry| entry.system() == Some(System::MacOs))
    }

    /// The pool's Linux servers, which Cloud makes worktrees on: each member that says it runs
    /// Linux, by its key, with its name.
    pub fn servers(&self) -> Vec<(DeviceId, Name)> {
        let held = self.held.lock();
        (held.pool.members())
            .filter(|(_, entry)| entry.address().is_some())
            .filter(|(_, entry)| entry.system().is_some_and(System::serves))
            .map(|(device, entry)| (*device, entry.name().clone()))
            .collect()
    }

    /// `device` as the phone names it in a sentence: by its name in the pool, "another host" for
    /// one it doesn't know.
    pub fn named(&self, device: &DeviceId) -> Named {
        let held = self.held.lock();
        let name = held.pool.member(device).map(|entry| entry.name().as_str());
        Named::as_is(name.unwrap_or("another host"))
    }

    /// Whether `host`'s control connection is up, or this phone is calling it again and hasn't
    /// yet failed to reach it: not offline.
    pub fn reachable(&self, host: &DeviceId) -> bool {
        self.links.is_up(host) || self.links.is_reconnecting(host)
    }

    /// Where `host`, a member, listens.
    pub fn address_of(&self, host: DeviceId) -> Result<SocketAddr, PhoneError> {
        self.held
            .lock()
            .pool
            .member(&host)
            .ok_or(PhoneError::UnknownDevice(host))?
            .address()
            .ok_or(PhoneError::NotAHost(host))
    }

    /// What a call to `member` found of it: how it differs from the member this phone knows,
    /// `None` when it proved its key under this wire number.
    pub fn heard(&self, member: DeviceId, differs: Option<Differs>) {
        let changed = {
            let mut held = self.held.lock();
            match differs {
                Some(_) if !held.pool.is_member(&member) => false,
                Some(differs) => held.differs.insert(member, differs.clone()) != Some(differs),
                None => held.differs.remove(&member).is_some(),
            }
        };
        if changed {
            self.feed.changed();
        }
    }

    /// Takes in what the host `host` admitted this phone with: its own entry, or, for a code,
    /// its whole pool, which makes this phone a member of that pool however it stood.
    pub fn take_in(self: &Arc<Self>, host: DeviceId, admission: Admission) {
        match admission {
            Admission::Member(entry) => self.merge(&Pool::of_one(host, entry)),
            Admission::Joined(pool) => self.joined(host, &pool, None),
        }
    }

    /// Takes in the pool of the host this phone joined with a code, in place of the one held:
    /// a phone holds no copy to merge (`docs/remote.md` 4), so joining from inside a pool leaves
    /// it for the joined one, and this phone's list is that host's, under a count of its joins
    /// raised with it. Of its entries, each that its own device signed; the members held that it
    /// lacks are let go. Only then are the hosts' connections kept, `host`'s with `first`, the one
    /// the join opened, so nothing a connection brings is read under the count before the join.
    pub fn joined(self: &Arc<Self>, host: DeviceId, pool: &Pool, first: Option<TcpStream>) {
        let mut fresh = Pool::default();
        if let Err(full) = fresh.merge(pool, &|_| true) {
            log::warn!("refused the pool a host joined this phone to: {full}");
            return;
        }
        let gone = {
            let mut held = self.held.lock();
            if self.is_stopped() {
                return;
            }
            let gone: Vec<DeviceId> = (held.pool.members())
                .map(|(device, _)| *device)
                .filter(|device| !fresh.is_member(device))
                .collect();
            held.pool = fresh;
            held.removed = false;
            held.joins += 1;
            held.differs.retain(|device, _| !gone.contains(device));
            if let Err(error) = kept::save(&saved::file(&self.config.folder), &held.pool) {
                log::warn!("couldn't keep the pool: {error}");
            }
            gone
        };
        self.feed.changed();
        for device in &gone {
            self.let_go(device);
        }
        links::keep(self, host, first);
        for other in self.hosts().into_iter().filter(|other| *other != host) {
            links::keep(self, other, None);
        }
    }

    /// Takes in a pool a host sent: of its entries, each that is newer than the one held and
    /// that its own device signed. A pool that removes this phone makes it forget its own.
    pub fn merge(self: &Arc<Self>, other: &Pool) {
        let me = self.device();
        let change = {
            let mut held = self.held.lock();
            if held.removed || self.is_stopped() {
                return;
            }
            let change = match held.pool.merge(other, &|_| true) {
                Ok(change) => change,
                Err(full) => {
                    log::warn!("refused a pool a host sent: {full}");
                    return;
                }
            };
            if change.is_empty() {
                return;
            }
            if change.is_removed(&me) {
                self.forget(&mut held);
                drop(held);
                self.forgotten();
                return;
            }
            if let Err(error) = kept::save(&saved::file(&self.config.folder), &held.pool) {
                log::warn!("couldn't keep the pool: {error}");
            }
            held.differs.retain(|device, _| !change.is_removed(device));
            change
        };
        self.feed.changed();
        for device in change.removed() {
            self.let_go(device);
        }
        for (device, entry) in change.entries() {
            if *device != me && entry.address().is_some() && !change.is_removed(device) {
                links::keep(self, *device, None);
            }
        }
    }

    /// Lets `device` go: its control connection closes, and what was reached of it is forgotten.
    fn let_go(&self, device: &DeviceId) {
        self.links.close(device);
        self.reached.forget(device);
        self.chats_open.forget(device);
        self.terminals_open.forget(device);
        lists::forget(self, device);
    }

    /// This phone is out of the pool for good: a member said it was removed, or it left.
    pub fn removed(&self) {
        let mut held = self.held.lock();
        if held.removed || self.is_stopped() {
            return;
        }
        self.forget(&mut held);
        drop(held);
        self.forgotten();
    }

    /// Forgets the pool, here and in the folder.
    fn forget(&self, held: &mut Held) {
        held.removed = true;
        held.pool = Pool::default();
        held.differs.clear();
        if let Err(error) = saved::forget(&self.config.folder) {
            log::error!("couldn't forget the pool kept: {error}");
        }
    }

    /// What follows forgetting the pool: every connection closes, and the feed says so.
    fn forgotten(&self) {
        log::warn!("this phone is out of the pool: its pool is forgotten");
        self.links.close_all();
        for host in self.reached.all() {
            self.let_go(&host);
        }
        self.feed.changed();
    }

    /// Keeps `link` as the control connection to `host` unless the phone was removed, stopped
    /// or heard `host` removed, checked under the pool's lock: a removal either finds the link
    /// and closes it or comes first and keeps it out. False when it isn't kept.
    pub fn enlist(&self, host: DeviceId, link: &Arc<Link>) -> bool {
        let kept = {
            let held = self.held.lock();
            let open = !held.removed && !held.pool.is_removed(&host) && !self.is_stopped();
            if open {
                self.links.register(host, Arc::clone(link));
            }
            open
        };
        if kept {
            self.feed.changed();
        }
        kept
    }
}
