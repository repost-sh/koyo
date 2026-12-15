//! Changes to the pool (`docs/remote.md` 4). Every one goes through [`Gateway::change`], which
//! takes in only entries their own devices signed at addresses the network admits, saves the pool
//! and only then holds it, with the count raised when it's this device's own join, and acts on
//! it: a device removed has its connections closed and its records dropped (`records`), but for
//! the pool's accounts and the account in use, which the device that removes it takes over first;
//! this device removed wipes its key, pool, records and contents and stops the daemon; then it
//! passes the change on to every control connection, and calls a host added. A change that would
//! fill the pool past its most, or can't be saved, is refused whole.

use std::fmt;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Instant;

use koyo_gateway_control::{
    Admission, Admitted, Ask, AskRefused, ControlMessage, Description, DeviceId, Entry, Failure,
    Full, Hello, Pool, Refusal, Secret, System, Verdict, kept,
};

use super::{Event, Gateway};
use crate::codes::Spent;
use crate::dialer;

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


/// What a change to the pool is, beside what it changes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Act {
    /// A device's word on itself, or a pool another device sent, taken in.
    Taking,
    /// This device's own join with a code, which raises the count of its joins.
    Joining,
    /// This device removing another, which takes over the pool's accounts and the account in use
    /// the device removed wrote before its records go (`Gateway::inherit`).
    Removing,
}

impl Gateway {
    /// This device on itself, as it is now: its name, the system and the build it runs, and
    /// `address` when it listens somewhere new. Said again, and signed, only when one of them
    /// changed, stamped later than the last time: so a build updated to says so as the gateway
    /// starts.
    pub fn see_self(self: &Arc<Self>, address: Option<SocketAddr>) {
        let entry = {
            let mut own = self.own.lock();
            let description = Description {
                name: self.config.name.clone(),
                address: address.or(own.address()),
                system: System::THIS,
                build: self.config.build.clone(),
            };
            *own = Entry::renewed(&self.key, description, Some(&own));
            own.clone()
        };
        if let Err(error) = self.see(self.device(), entry) {
            log::error!("couldn't take this device's own entry in: {error}");
        }
    }

    /// Takes in `device`'s own word on itself.
    pub fn see(self: &Arc<Self>, device: DeviceId, entry: Entry) -> Result<(), Unchanged> {
        self.change(None, Act::Taking, |pool, admits| pool.see(device, entry, admits))
    }

    /// Who the caller of `hello` from `source`, its key proven, is to this host: a member, a
    /// device its code lets join, or neither. A removed key is refused whatever it presents, and
    /// an entry that doesn't hold for the key whoever presents it. A code presented is spent, a
    /// member's too, and refused unless it's live: the feed says the device it admitted.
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
            .holds_for(&hello.key, &|ip| self.admits(ip))
        {
            return Verdict::Refused(Refusal::BadEntry);
        }
        let spent = match code {
            Some(code) => {
                let Some(spent) = self.codes.lock().spend(code, source, Instant::now()) else {
                    return Verdict::Refused(Refusal::CodeRefused);
                };
                let how = if member { "presented" } else { "joined with" };
                log::info!("{} ({}) {how} a code", hello.entry.name(), hello.key);
                Some(spent)
            }
            None => None,
        };
        if let Err(error) = self.see(hello.key, hello.entry.clone()) {
            log::error!("couldn't take {} in: {error}", hello.key);
            return Verdict::Refused(Refusal::Unchanged(error.to_string()));
        }
        if let Some(spent) = spent {
            self.admitted(spent, hello.key, !member);
        }
        self.heard(hello.key, None);
        if member {
            Verdict::Admitted(self.own_entry())
        } else {
            Verdict::Joined(self.pool())
        }
    }

    /// Says in the feed that the code `spent` admitted `device`, which `joined` the pool with it
    /// or was a member already, until the code's lifetime ends.
    fn admitted(&self, spent: Spent, device: DeviceId, joined: bool) {
        {
            let mut held = self.held.lock();
            let now = Instant::now();
            held.admitted.retain(|(_, until)| now < *until);
            let admitted = Admitted {
                code: spent.id,
                device,
                joined,
            };
            held.admitted.push((admitted, spent.until));
        }
        self.feed.changed();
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
                self.change(Some(host), Act::Joining, |mine, admits| mine.merge(&pool, admits))
            }
        }
    }

    /// Takes in the pool a gateway connected to sends.
    pub fn merge_from(self: &Arc<Self>, pool: &Pool, from: DeviceId) -> Result<(), Unchanged> {
        self.change(Some(from), Act::Taking, |mine, admits| mine.merge(pool, admits))
    }

    /// Removes `device` from the pool for good, this device taking over the pool's accounts and
    /// the account in use it wrote.
    pub fn remove(self: &Arc<Self>, device: DeviceId) -> Result<(), Failure> {
        if self.held.lock().pool.entry(&device).is_none() {
            return Err(Failure::UnknownDevice(device));
        }
        log::info!("removing {device} from the pool");
        self.change(None, Act::Removing, |pool, _| pool.remove(device))
            .map_err(|error| Failure::Failed(error.to_string()))
    }

    /// A member said this device was removed.
    pub fn removed_self(self: &Arc<Self>) {
        let me = self.device();
        if let Err(error) = self.change(None, Act::Taking, |pool, _| pool.remove(me)) {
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

    /// Changes the pool with `mutate`, given what the network admits, which returns the
    /// change, as `act` says: a change that came from the control connection to `from` isn't
    /// sent back there; one that is this device's own join with a code raises the count of its
    /// joins as the pool is held; one that removes other devices takes over the pool's accounts
    /// and the account in use they wrote, passed on before the change, so every gateway holds
    /// them before it drops the devices' records. The pool held is the one saved: a change
    /// refused, or not saved, leaves it as it was.
    fn change(
        self: &Arc<Self>,
        from: Option<DeviceId>,
        act: Act,
        mutate: impl FnOnce(&mut Pool, &dyn Fn(IpAddr) -> bool) -> Result<Pool, Full>,
    ) -> Result<(), Unchanged> {
        let me = self.device();
        let (change, inherited) = {
            let mut held = self.held.lock();
            let mut next = held.pool.clone();
            let change =
                mutate(&mut next, &|ip| self.admits(ip)).map_err(Unchanged::Full)?;
            if change.is_empty() {
                return Ok(());
            }
            if change.is_removed(&me) {
                self.wipe();
            } else {
                kept::save(&self.config.dir.pool(), &next).map_err(Unchanged::Unsaved)?;
            }
            held.pool = next;
            if act == Act::Joining {
                held.joins += 1;
            }
            held.behind.retain(|device, _| !change.is_removed(device));
            let others: Vec<DeviceId> =
                (change.removed()).filter(|device| **device != me).copied().collect();
            let mut inherited = Vec::new();
            if !others.is_empty() {
                if act == Act::Removing && !change.is_removed(&me) {
                    inherited = self.inherit(&mut held, &others);
                }
                self.drop_removed(&mut held);
            }
            (change, inherited)
        };
        self.pass_on(None, &inherited);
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
    /// pool of its own, with no records and no contents, whatever files are left. A device that
    /// leaves the pool follows no one and runs as none of its accounts: what it was as a host,
    /// and what a process started here is given, go too.
    fn wipe(&self) {
        let dir = &self.config.dir;
        let files = [
            dir.key(),
            dir.pool(),
            dir.harness_files(),
            dir.as_host(),
            dir.start_environment(),
        ];
        for path in files {
            if let Err(error) = std::fs::remove_file(&path)
                && error.kind() != io::ErrorKind::NotFound
            {
                log::error!("couldn't delete {}: {error}", path.display());
            }
        }
        for folder in [dir.records(), dir.contents()] {
            if let Err(error) = std::fs::remove_dir_all(&folder)
                && error.kind() != io::ErrorKind::NotFound
            {
                log::error!("couldn't delete {}: {error}", folder.display());
            }
        }
    }
}
