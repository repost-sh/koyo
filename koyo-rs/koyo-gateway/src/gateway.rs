//! The gateway's state, shared by its threads: its key, its copy of the pool and the codes it
//! showed, its control connections and forwards, where it listens, which members speak another
//! wire number, the count of its own joins with a code, and the option to stay awake. Every
//! change to the pool goes through [`Gateway::change`], which takes in only entries their own
//! devices signed at addresses the network admits, saves the pool and only then holds it, with
//! the count raised when it's this device's own join, and acts on it: a device removed has its
//! connections closed, this device removed wipes its key and pool and stops the daemon; then it
//! passes the change on to every control connection, and calls a host added. A change that would
//! fill the pool past its most, or can't be saved, is refused whole. Every change to what
//! [`Gateway::snapshot`] reads nudges the feed.
//!
//! What the gateway may do to the machine beyond its network, keep a Mac awake and update this
//! host, it's given ([`Machine`]).

use std::collections::HashMap;
use std::fmt;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use koyo_gateway_control::{
    Admission, Ask, AskRefused, Behind, Code, ControlMessage, DeviceId, Entry, Failure, Full,
    Hello, KeyPair, Listening, Member, Pool, Refusal, Secret, Service, Signer as _, Snapshot,
    Status, Verdict, kept,
};
use parking_lot::Mutex;

use crate::awake::StayAwake;
use crate::codes::Codes;
use crate::config::Config;
use crate::dialer;
use crate::feed::Feed;
use crate::forward::{Ends, Forwards};
use crate::links::{Link, Links};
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

/// Why the pool took no change.
#[derive(Debug)]
pub enum Unchanged {
    Full(Full),
    /// Its file couldn't be written, so the change isn't held either.
    Unsaved(io::Error),
}

impl fmt::Display for Unchanged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unchanged::Full(full) => write!(f, "{full}"),
            Unchanged::Unsaved(error) => write!(f, "couldn't save the pool: {error}"),
        }
    }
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
    pub network: Box<dyn Network>,
    pub links: Links,
    pub forwards: Forwards,
    pub feed: Feed,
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

/// The pool and what's known along with it, under one lock.
#[derive(Default)]
struct Held {
    pool: Pool,
    /// The members a call this gateway made found on another wire number, and which side is
    /// behind, so a member removed takes its entry with it.
    behind: HashMap<DeviceId, Behind>,
    /// How many times this device joined a pool with a code since the gateway started
    /// ([`Snapshot::joins`]), so no snapshot shows the pool a join merged in under the count
    /// before it.
    joins: u64,
}

impl Gateway {
    pub fn new(
        config: Config,
        port: u16,
        key: KeyPair,
        network: Box<dyn Network>,
        pool: Pool,
        machine: Machine,
        events: Sender<Event>,
    ) -> Arc<Gateway> {
        let own = pool
            .entry(&key.device())
            .cloned()
            .unwrap_or_else(|| Entry::renewed(&key, &config.name, None, None));
        Arc::new(Gateway {
            config,
            port,
            key,
            network,
            links: Links::default(),
            forwards: Forwards::default(),
            feed: Feed::default(),
            machine,
            updating: Arc::default(),
            held: Mutex::new(Held {
                pool,
                ..Held::default()
            }),
            own: Mutex::new(own),
            codes: Mutex::default(),
            listening: Mutex::new(Listening::Absent),
            events,
        })
    }

    /// A gateway named `name` in the test's own process, on `network`, in a folder of its own
    /// under `root`, with a new key and a pool of one, updating with `updater`.
    #[cfg(test)]
    pub fn in_process(
        root: &std::path::Path,
        name: &str,
        network: Box<dyn Network>,
        updater: Option<Box<dyn Updater>>,
    ) -> Arc<Gateway> {
        let dir = root.join("gateway").to_string_lossy().into_owned();
        let args = ["--dir", &dir, "--name", name, "--network", "loopback"];
        let config = Config::from_args("0.1.0", args.map(str::to_owned)).unwrap();
        std::fs::create_dir_all(config.dir.root()).unwrap();
        let key = KeyPair::from_seed(&koyo_gateway_control::random().unwrap()).unwrap();
        let machine = Machine {
            stay_awake: None,
            updater,
        };
        let (events, _) = crossbeam_channel::unbounded();
        Gateway::new(config, 0, key, network, Pool::default(), machine, events)
    }

    pub fn device(&self) -> DeviceId {
        self.key.device()
    }

    pub fn own_entry(&self) -> Entry {
        self.own.lock().clone()
    }

    pub fn pool(&self) -> Pool {
        self.held.lock().pool.clone()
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
                connected: self.links.is_up(device),
                this_device: *device == me,
                behind: held.behind.get(device).cloned(),
            })
            .collect()
    }

    /// The state as a whole, as the feed sends it: the members and the count of this device's
    /// joins read under one lock of the pool.
    pub fn snapshot(&self) -> Snapshot {
        let status = self.status();
        let held = self.held.lock();
        Snapshot {
            status,
            members: self.members_of(&held),
            joins: held.joins,
        }
    }

    /// What a call between this gateway and `member` found of their wire numbers: which side is
    /// behind when they differ, `None` when they agree.
    pub fn heard(&self, member: DeviceId, behind: Option<Behind>) {
        let changed = {
            let mut held = self.held.lock();
            match behind {
                Some(_) if !held.pool.is_member(&member) => false,
                Some(behind) => held.behind.insert(member, behind.clone()) != Some(behind),
                None => held.behind.remove(&member).is_some(),
            }
        };
        if changed {
            self.feed.changed();
        }
    }

    /// Switches the option to stay awake while plugged in, where the system has one.
    pub fn set_stay_awake(&self, on: bool) -> Result<(), Failure> {
        self.machine
            .stay_awake
            .as_deref()
            .ok_or(Failure::NoStayAwake)?
            .set(on)?;
        self.feed.changed();
        Ok(())
    }

    /// A code for this gateway's address, good for `lifetime`.
    pub fn mint(&self, lifetime: Duration) -> Result<Code, Failure> {
        let address = match &*self.listening.lock() {
            Listening::At(addresses) => addresses.first().copied(),
            Listening::Absent => None,
            Listening::Failed(detail) => {
                return Err(Failure::Failed(format!(
                    "this gateway listens nowhere: {detail}"
                )));
            }
        }
        .ok_or(Failure::NoNetwork)?;
        let secret = self
            .codes
            .lock()
            .mint(lifetime, Instant::now())
            .map_err(|error| Failure::Failed(error.to_string()))?;
        Ok(Code {
            address,
            secret,
            lifetime,
        })
    }

    /// This device on itself, as it is now: its name, and `address` when it listens somewhere
    /// new. Said again, and signed, only when either changed, stamped later than the last time.
    pub fn see_self(self: &Arc<Self>, address: Option<SocketAddr>) {
        let entry = {
            let mut own = self.own.lock();
            let address = address.or(own.address());
            *own = Entry::renewed(&self.key, &self.config.name, address, Some(&own));
            own.clone()
        };
        if let Err(error) = self.see(self.device(), entry) {
            log::error!("couldn't take this device's own entry in: {error}");
        }
    }

    /// Takes in `device`'s own word on itself.
    pub fn see(self: &Arc<Self>, device: DeviceId, entry: Entry) -> Result<(), Unchanged> {
        self.change(None, false, |pool, admits| pool.see(device, entry, admits))
    }

    /// Who the caller of `hello` from `source`, its key proven, is to this host: a member, a
    /// device its code lets join, or neither. A removed key is refused whatever it presents, and
    /// an entry that doesn't hold for the key whoever presents it.
    pub fn admit(self: &Arc<Self>, source: IpAddr, hello: &Hello, code: Option<Secret>) -> Verdict {
        let (removed, member) = {
            let held = self.held.lock();
            let pool = &held.pool;
            (pool.is_removed(&hello.key), pool.is_member(&hello.key))
        };
        if removed {
            return Verdict::Refused(Refusal::Removed);
        }
        if !member && code.is_none() {
            return Verdict::Refused(Refusal::NotInPool);
        }
        if !hello
            .entry
            .holds_for(&hello.key, &|ip| self.network.admits(ip))
        {
            return Verdict::Refused(Refusal::BadEntry);
        }
        if let Some(code) = code.filter(|_| !member) {
            if !self.codes.lock().spend(code, source, Instant::now()) {
                return Verdict::Refused(Refusal::CodeRefused);
            }
            log::info!("{} ({}) joined with a code", hello.entry.name(), hello.key);
        }
        if let Err(error) = self.see(hello.key, hello.entry.clone()) {
            log::error!("couldn't take {} in: {error}", hello.key);
            return Verdict::Refused(Refusal::Unchanged(error.to_string()));
        }
        self.heard(hello.key, None);
        if member {
            Verdict::Admitted(self.own_entry())
        } else {
            Verdict::Joined(self.pool())
        }
    }

    /// Takes in what the gateway `host` admitted this device with: a member's entry, or, for this
    /// device's code, its pool, which raises the count of this device's joins as it's merged.
    pub fn take_in(
        self: &Arc<Self>,
        host: DeviceId,
        admission: Admission,
    ) -> Result<(), Unchanged> {
        match admission {
            Admission::Member(entry) => self.see(host, entry),
            Admission::Joined(pool) => {
                self.change(Some(host), true, |mine, admits| mine.merge(&pool, admits))
            }
        }
    }

    /// Takes in the pool a gateway connected to sends.
    pub fn merge_from(self: &Arc<Self>, pool: &Pool, from: DeviceId) -> Result<(), Unchanged> {
        self.change(Some(from), false, |mine, admits| mine.merge(pool, admits))
    }

    /// Removes `device` from the pool for good.
    pub fn remove(self: &Arc<Self>, device: DeviceId) -> Result<(), Failure> {
        if self.held.lock().pool.entry(&device).is_none() {
            return Err(Failure::UnknownDevice(device));
        }
        log::info!("removing {device} from the pool");
        self.change(None, false, |pool, _| pool.remove(device))
            .map_err(|error| Failure::Failed(error.to_string()))
    }

    /// A member said this device was removed.
    pub fn removed_self(self: &Arc<Self>) {
        let me = self.device();
        if let Err(error) = self.change(None, false, |pool, _| pool.remove(me)) {
            log::error!("couldn't remove this device: {error}");
        }
    }

    /// A phone's request.
    pub fn answer(self: &Arc<Self>, ask: &Ask) -> Result<Pool, AskRefused> {
        match ask {
            Ask::Pool => Ok(self.pool()),
            Ask::Remove(device) => match self.remove(*device) {
                Ok(()) => Ok(self.pool()),
                Err(Failure::UnknownDevice(device)) => Err(AskRefused::UnknownDevice(device)),
                Err(failure) => Err(AskRefused::Unchanged(failure.to_string())),
            },
        }
    }

    /// Keeps `link` as the control connection to `peer` while `peer` is a member, checked
    /// under the pool's lock: a removal either finds the link and closes it or comes first
    /// and keeps it out. False when it isn't kept.
    pub fn enlist_link(&self, peer: DeviceId, link: Link) -> bool {
        let kept = {
            let held = self.held.lock();
            held.pool.is_member(&peer) && self.links.register(peer, link)
        };
        if kept {
            self.feed.changed();
        }
        kept
    }

    /// Keeps `ends` as a forward of `device`'s while `device` is a member, as
    /// [`enlist_link`](Gateway::enlist_link) does; its number, to forget it by.
    pub fn enlist_forward(&self, device: DeviceId, ends: Arc<Ends>) -> Option<u64> {
        let held = self.held.lock();
        held.pool
            .is_member(&device)
            .then(|| self.forwards.insert(device, ends))
    }

    /// The socket of `service` on this host, connected.
    pub fn open_service(&self, service: Service) -> Result<UnixStream, Refusal> {
        let socket = self
            .config
            .services
            .get(&service)
            .ok_or(Refusal::NotOffered(service))?;
        koyo_daemon::connect(socket)
            .map_err(|error| Refusal::ServiceDown(service, error.to_string()))
    }

    /// The call to `host` is over; a link to it that ended meanwhile goes now if the call didn't
    /// replace it (`links`).
    pub fn done_dialing(&self, host: DeviceId) {
        if self.links.done_dialing(host) {
            self.feed.changed();
        }
    }

    /// Changes the pool with `mutate`, given what the network admits, which returns the
    /// change; a change that came from the control connection to `from` isn't sent back there,
    /// and one that is this device's own join with a code, `joined`, raises the count of its
    /// joins as the pool is held. The pool held is the one saved: a change refused, or not
    /// saved, leaves it as it was.
    fn change(
        self: &Arc<Self>,
        from: Option<DeviceId>,
        joined: bool,
        mutate: impl FnOnce(&mut Pool, &dyn Fn(IpAddr) -> bool) -> Result<Pool, Full>,
    ) -> Result<(), Unchanged> {
        let me = self.device();
        let change = {
            let mut held = self.held.lock();
            let mut next = held.pool.clone();
            let change =
                mutate(&mut next, &|ip| self.network.admits(ip)).map_err(Unchanged::Full)?;
            if change.is_empty() {
                return Ok(());
            }
            if change.is_removed(&me) {
                self.wipe();
            } else {
                kept::save(&self.config.dir.pool(), &next).map_err(Unchanged::Unsaved)?;
            }
            held.pool = next;
            if joined {
                held.joins += 1;
            }
            held.behind.retain(|device, _| !change.is_removed(device));
            change
        };
        self.feed.changed();
        for device in change.removed() {
            if *device == me {
                log::warn!("this device was removed from the pool: its key and pool are gone");
                self.send(Event::Removed);
            } else {
                log::info!("{device} was removed from the pool");
                self.links.close(device);
                self.forwards.close(device);
            }
        }
        let new_host = change
            .entries()
            .any(|(device, entry)| *device != me && entry.address().is_some());
        self.links.send_all(&ControlMessage::Merge(change), from);
        if new_host {
            dialer::keep_links(self);
        }
        Ok(())
    }

    /// Deletes the key first: a crash after it leaves no key, and a key made anew starts a
    /// pool of its own whatever pool file is left.
    fn wipe(&self) {
        for path in [self.config.dir.key(), self.config.dir.pool()] {
            if let Err(error) = std::fs::remove_file(&path)
                && error.kind() != io::ErrorKind::NotFound
            {
                log::error!("couldn't delete {}: {error}", path.display());
            }
        }
    }
}
