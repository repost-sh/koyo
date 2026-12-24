//! The phone's state, shared by its threads: its key, its identity in a handshake and its word on
//! itself, the last pool it read and whether it was removed, which hosts were set up again, and
//! its connections. Every change to the pool goes through [`Shared::merge`], which takes in an
//! entry only where its own device signed it, keeps the pool in the folder, closes the connection
//! to a host removed, dials a host it hears of, and nudges the feed; joining with a code goes
//! through [`Shared::joined`], which does the same with the joined pool in place of the one held,
//! under a new count of this phone's joins.
//! A phone holds no copy of the pool to merge with the hosts': it sends them its own entry alone,
//! and takes in what they send, the address of an entry included.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, select};
use koyo_pool_api::{Build, DeviceId, Entry, KeyPair, Name, Pool, Signer as _, System, pool_file};
use koyo_rpc::tls::Identity;
use koyo_workspace_api::words::Named;
use parking_lot::Mutex;

use crate::error::PhoneError;
use crate::feed::Feed;
use crate::follows::Follows;
use crate::host::{self, Connections, Reach, Up};
use crate::layouts::Layouts;
use crate::lists::{self, Lists};
use crate::phone::Config;
use crate::saved;
use crate::services::Hosts;
use crate::spaces::{self, Spaces};
use crate::state::{Device, DeviceState, State};
use crate::terminals::Terminals;
use crate::{chats, follows, home, layouts};

pub struct Shared {
    pub key: KeyPair,
    /// The key's certificate, which this phone proves itself with in every handshake.
    pub identity: Identity,
    pub config: Config,
    /// What this phone says of itself to every host: its name, its build, and no address.
    pub own: Entry,
    held: Mutex<Held>,
    pub connections: Connections,
    /// The hosts' service clients made so far, and how their services stand.
    pub reached: Hosts,
    /// The threads the app opened.
    pub chats_open: chats::Open,
    /// The terminals the app attached.
    pub terminals_open: Terminals,
    /// What's followed of each host's lists.
    pub lists: Lists,
    /// What's kept followed of the pool's Macs, and the checkouts of its hosts.
    pub follows: Follows,
    /// What each Mac's app lists of its worktrees' tabs, and each worktree's layout handed on.
    pub layouts: Layouts,
    /// Each Mac's spaces, which the home is listed in.
    pub spaces: Spaces,
    /// What was heard of each host's parts the home is made of, what the home took of each, and
    /// the host picked on it.
    pub home: home::Kept,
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
    /// The hosts a dial found another key at: each was set up again, a new device. A host removed
    /// takes its place here with it.
    set_up_again: HashSet<DeviceId>,
}

impl Shared {
    pub fn new(
        (key, identity): (KeyPair, Identity),
        config: Config,
        own: Entry,
        pool: Pool,
        stop: Receiver<()>,
    ) -> Arc<Shared> {
        Arc::new(Shared {
            key,
            identity,
            config,
            own,
            held: Mutex::new(Held {
                pool,
                removed: false,
                joins: 0,
                set_up_again: HashSet::new(),
            }),
            connections: Connections::default(),
            reached: Hosts::default(),
            chats_open: chats::Open::default(),
            terminals_open: Terminals::default(),
            lists: Lists::default(),
            follows: Follows::default(),
            layouts: Layouts::default(),
            spaces: Spaces::default(),
            home: home::Kept::default(),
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
        self.connections.close_all();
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
                build: entry.build().clone(),
                system: entry.system(),
                state: if *device == me {
                    DeviceState::ThisDevice
                } else if entry.address().is_none() {
                    DeviceState::NotAHost
                } else {
                    match self.connections.reach(device) {
                        Reach::Up(_) => DeviceState::Connected,
                        Reach::Calling => DeviceState::Reconnecting,
                        Reach::Unreached if held.set_up_again.contains(device) => {
                            DeviceState::SetUpAgain
                        }
                        Reach::Unreached => DeviceState::Offline,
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

    /// Whether `device` is one of the pool's Macs (`is_a_mac`).
    pub fn is_mac(&self, device: DeviceId) -> bool {
        let held = self.held.lock();
        held.pool.member(&device).is_some_and(is_a_mac)
    }

    /// The pool's Macs (`is_a_mac`).
    pub fn macs(&self) -> HashSet<DeviceId> {
        let held = self.held.lock();
        (held.pool.members())
            .filter(|(_, entry)| is_a_mac(entry))
            .map(|(device, _)| *device)
            .collect()
    }

    /// The pool's Linux servers, which Cloud makes worktrees on: each member that says it runs
    /// Linux, by its key, with its name.
    pub fn servers(&self) -> Vec<(DeviceId, Name)> {
        let held = self.held.lock();
        (held.pool.members())
            .filter(|(_, entry)| entry.address().is_some())
            .filter(|(_, entry)| entry.system().serves())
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

    /// Whether `host`'s connection is up, or this phone is dialing it again and hasn't yet failed
    /// to reach it: not offline.
    pub fn reachable(&self, host: &DeviceId) -> bool {
        self.connections.reach(host) != Reach::Unreached
    }

    /// The build `host` runs, as its entry says, while it's a member.
    pub fn build_of(&self, host: DeviceId) -> Option<Build> {
        let held = self.held.lock();
        held.pool.member(&host).map(|entry| entry.build().clone())
    }

    /// What this phone says of itself to a host, on an exchange and as it joins: a pool of its
    /// own entry alone.
    pub fn own_pool(&self) -> Pool {
        Pool::of_one(self.device(), self.own.clone())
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

    /// What a dial of `member` found of it: whether another key answered at its address, so it
    /// was set up again, or the key it had.
    pub fn heard(&self, member: DeviceId, set_up_again: bool) {
        let changed = {
            let mut held = self.held.lock();
            if !set_up_again {
                held.set_up_again.remove(&member)
            } else if held.pool.is_member(&member) {
                held.set_up_again.insert(member)
            } else {
                false
            }
        };
        if changed {
            self.feed.changed();
        }
    }

    /// Takes in the pool of the host this phone joined with a code, in place of the one held:
    /// a phone holds no copy to merge (`docs/remote.md` 4), so joining from inside a pool leaves
    /// it for the joined one, and this phone's list is that host's, under a count of its joins
    /// raised with it. Of its entries, each that its own device signed; the members held that it
    /// lacks are let go. Only then are the hosts' connections kept, so nothing a connection brings
    /// is read under the count before the join.
    pub fn joined(self: &Arc<Self>, host: DeviceId, pool: &Pool) {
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
            held.set_up_again.retain(|device| !gone.contains(device));
            if let Err(error) = pool_file::save(&saved::file(&self.config.folder), &held.pool) {
                log::warn!("couldn't keep the pool: {error}");
            }
            gone
        };
        self.feed.changed();
        for device in &gone {
            self.let_go(device);
        }
        host::keep(self, host);
        for other in self.hosts().into_iter().filter(|other| *other != host) {
            host::keep(self, other);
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
            if let Err(error) = pool_file::save(&saved::file(&self.config.folder), &held.pool) {
                log::warn!("couldn't keep the pool: {error}");
            }
            held.set_up_again.retain(|device| !change.is_removed(device));
            change
        };
        self.feed.changed();
        for device in change.removed() {
            self.let_go(device);
        }
        for (device, entry) in change.entries() {
            if *device != me && entry.address().is_some() && !change.is_removed(device) {
                host::keep(self, *device);
            }
        }
    }

    /// Lets `device` go: its connection closes, what's followed of it is let go, and what was
    /// reached of it is forgotten.
    pub(crate) fn let_go(&self, device: &DeviceId) {
        self.connections.close(device);
        follows::leave_host(self, *device);
        self.reached.forget(device);
        self.chats_open.forget(device);
        self.terminals_open.forget(device);
        lists::forget(self, device);
        layouts::forget(self, device);
        spaces::forget(self, device);
        home::forget(self, device);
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

    /// Forgets the pool, here and in the folder, and the home kept there.
    fn forget(&self, held: &mut Held) {
        held.removed = true;
        held.pool = Pool::default();
        held.set_up_again.clear();
        if let Err(error) = saved::forget(&self.config.folder) {
            log::error!("couldn't forget the pool kept: {error}");
        }
        home::forget_kept(self);
    }

    /// What follows forgetting the pool: every connection closes, and the feed says so.
    fn forgotten(&self) {
        log::warn!("this phone is out of the pool: its pool is forgotten");
        self.connections.close_all();
        for host in self.reached.all() {
            self.let_go(&host);
        }
        self.feed.changed();
    }

    /// Keeps `up` as the connection to `host` unless the phone was removed, stopped or heard
    /// `host` removed, checked under the pool's lock: a removal either finds the connection and
    /// lets it go or comes first and keeps it out. False when it isn't kept.
    pub fn enlist(&self, host: DeviceId, up: &Up) -> bool {
        let kept = {
            let held = self.held.lock();
            let open = !held.removed && !held.pool.is_removed(&host) && !self.is_stopped();
            if open {
                self.connections.register(host, up.clone());
            }
            open
        };
        if kept {
            self.feed.changed();
        }
        kept
    }
}

/// Whether the member `entry` is a Mac whose app the phone asks for layouts: it says it runs
/// macOS, and listens somewhere, as a Mac with no address can't be asked.
fn is_a_mac(entry: &Entry) -> bool {
    entry.system() == System::MacOs && entry.address().is_some()
}

#[cfg(test)]
mod tests;
