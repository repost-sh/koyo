//! Changes to the pool (DESIGN 2.2, 1.7). Every one goes through [`Gateway::change`], which
//! takes in only entries their own devices signed at addresses the network admits, saves the pool
//! and only then holds it, with the count raised when it's this device's own join, and acts on
//! it: it passes the change on to every exchange but the one it came on; then a device removed
//! has its connections ended, which a removed phone hears the change on first, its handshakes
//! refused from then on, and its records dropped (`records`), but for the pool's accounts and the
//! account in use, which the device that removes it takes over first; this device removed wipes
//! its key, pool, records and contents and stops the daemon; and the gateway calls a host added,
//! or one that said something new of itself. A change that would fill the pool past its most, or
//! can't be saved, is refused whole.

use std::fmt;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Instant;

use koyo_gateway_control::{Description, DeviceId, Entry, Full, Pool, System, pool_file};
use koyo_pool_api::failure::{ErrorCode, Failure};
use koyo_pool_api::joining::Joined;
use koyo_pool_api::local::{Admitted, CodeId};

use super::{Event, Gateway};
use crate::front::out::Out;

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

impl From<Unchanged> for Failure {
    fn from(unchanged: Unchanged) -> Self {
        let code = match &unchanged {
            Unchanged::Full(_) => ErrorCode::PoolFull,
            Unchanged::Unsaved(_) => ErrorCode::NotSaved,
        };
        Failure::new(code, unchanged.to_string())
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

    /// Says in the feed that code `code`, whose lifetime ends `until`, admitted `device`, which
    /// `joined` the pool with it or was a member already, until the code's lifetime ends.
    pub fn admitted(&self, code: CodeId, until: Instant, device: DeviceId, joined: bool) {
        {
            let mut held = self.held.lock();
            let now = Instant::now();
            held.admitted.retain(|(_, until)| now < *until);
            let admitted = Admitted {
                code,
                device,
                joined,
            };
            held.admitted.push((admitted, until));
        }
        self.feed.changed();
    }

    /// Takes in `pool`, which `joiner` sent once it proved this gateway's code: what the join
    /// came to, the pool as it is now and whether `joiner` joined with it, rather than being a
    /// member already.
    pub fn joined(self: &Arc<Self>, joiner: DeviceId, pool: &Pool) -> Result<Joined, Failure> {
        let member = self.is_member(&joiner);
        self.merge_from(pool, joiner)?;
        log::info!("{joiner} {} with a code", if member { "joined again" } else { "joined" });
        Ok(Joined {
            pool: self.pool(),
            joined: !member,
        })
    }

    /// Takes in the pool of `host`, whose code this device joined with: as this device's own
    /// join, which raises the count of its joins, when it `joined`; as any merge when it was a
    /// member already.
    pub fn took_join(self: &Arc<Self>, host: DeviceId, joined: &Joined) -> Result<(), Unchanged> {
        let act = if joined.joined { Act::Joining } else { Act::Taking };
        self.change(Some(host), act, |mine, admits| mine.merge(&joined.pool, admits))
    }

    /// Takes in the pool an exchange with `from` sent.
    pub fn merge_from(self: &Arc<Self>, pool: &Pool, from: DeviceId) -> Result<(), Unchanged> {
        self.change(Some(from), Act::Taking, |mine, admits| mine.merge(pool, admits))
    }

    /// Removes `device` from the pool for good, this device taking over the pool's accounts and
    /// the account in use it wrote.
    pub fn remove(self: &Arc<Self>, device: DeviceId) -> Result<(), Failure> {
        if self.held.lock().pool.entry(&device).is_none() {
            return Err(Failure::new(
                ErrorCode::UnknownDevice,
                format!("No device {device} in the pool."),
            ));
        }
        log::info!("removing {device} from the pool");
        self.change(None, Act::Removing, |pool, _| pool.remove(device))
            .map_err(Failure::from)
    }

    /// A member said this device was removed.
    pub fn removed_self(self: &Arc<Self>) {
        let me = self.device();
        if let Err(error) = self.change(None, Act::Taking, |pool, _| pool.remove(me)) {
            log::error!("couldn't remove this device: {error}");
        }
    }

    /// The address `host`, a member, listens at: `None` for a phone, or a device the pool doesn't
    /// list.
    pub fn address_of(&self, host: &DeviceId) -> Option<SocketAddr> {
        self.held.lock().pool.member(host).and_then(Entry::address)
    }

    /// Changes the pool with `mutate`, given what the network admits, which returns the
    /// change, as `act` says: a change that came from an exchange with `from` isn't sent back to
    /// it; one that is this device's own join with a code raises the count of its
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
                pool_file::save(&self.config.dir.pool(), &next).map_err(Unchanged::Unsaved)?;
            }
            held.pool = next;
            if act == Act::Joining {
                held.joins += 1;
            }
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
        self.peers.send_pool(&change, from);
        for device in change.removed() {
            if *device == me {
                log::warn!("this device was removed from the pool: its key and pool are gone");
                self.send(Event::Removed);
            } else {
                log::info!("{device} was removed from the pool");
                self.peers.cut(device);
                self.out.forget(device);
            }
        }
        let hosts: Vec<DeviceId> = (change.entries())
            .filter(|(device, entry)| **device != me && entry.address().is_some())
            .map(|(device, _)| *device)
            .collect();
        if !hosts.is_empty() {
            Out::keep(self, &hosts);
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
