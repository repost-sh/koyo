//! The pool of the person's devices: two sets of keys that only grow, the devices added and the
//! devices removed. A member is one added and not removed; a removed key
//! is never a member again. Two copies merge by taking the union of both sets, whatever order
//! they meet in, so every host that hears every change agrees with no clock and no version.
//!
//! Each added device carries its entry: the name it gives itself, where its gateway listens, the
//! system it runs and the build it runs, as it last said, stamped by its own clock and signed by
//! its own key. Anyone may pass an entry on; only the device can make one, as a merge takes an
//! entry only where its signature verifies for the key it sits under. So the stamps of one
//! device's entries come from one clock, and the latest wins. Nor does a merge take an entry whose
//! address the network doesn't admit: a gateway calls no one off it. A device says its entry again
//! as it starts, when any of it changed, as its build does with each update.
//!
//! A pool holds at most [`MAX_KEYS`] keys, added and removed together, and a name at most
//! [`Name::MAX`] bytes, so the largest pool goes in one message of the wire with room to spare
//! (`convert::tests`).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::device::{DeviceId, Signature, Signer};
use crate::system::System;
use crate::text::{Build, Name};

/// The most keys a pool holds, added and removed together: every device that ever joined it.
pub const MAX_KEYS: usize = 1024;

/// A device as it last described itself, signed by its key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Shown, never trusted.
    pub(crate) name: Name,
    /// Where its gateway listens; `None` for a phone, or a computer that hasn't listened yet.
    pub(crate) address: Option<SocketAddr>,
    /// The system it runs.
    pub(crate) system: System,
    /// The build it runs.
    pub(crate) build: Build,
    /// When it said so: milliseconds since the Unix epoch, by its own clock.
    pub(crate) at: u64,
    /// The device's signature of the rest ([`message`]).
    pub(crate) signature: Signature,
}

/// What a device says of itself in its entry, beside when it said it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Description {
    pub name: Name,
    /// Where its gateway listens, if anywhere.
    pub address: Option<SocketAddr>,
    pub system: System,
    pub build: Build,
}

impl Entry {
    /// `signer`'s word on itself, `description`, said at `at`.
    pub fn signed(signer: &dyn Signer, description: Description, at: u64) -> Entry {
        let Description {
            name,
            address,
            system,
            build,
        } = description;
        let mut entry = Entry {
            name,
            address,
            system,
            build,
            at,
            signature: Signature::from_bytes([0; 64]),
        };
        entry.signature = signer.sign(&message(&signer.device(), &entry));
        entry
    }

    /// `signer`'s word on itself, `description`: `last`, what it said before, while that says the
    /// same, so saying it again says nothing new; else signed anew, stamped later than `last`.
    pub fn renewed(signer: &dyn Signer, description: Description, last: Option<&Entry>) -> Entry {
        match last {
            Some(entry) if entry.description() == description => entry.clone(),
            _ => {
                let after = last.map_or(0, |entry| entry.at.saturating_add(1));
                Entry::signed(signer, description, now_ms().max(after))
            }
        }
    }

    /// What it says, beside when.
    pub fn description(&self) -> Description {
        Description {
            name: self.name.clone(),
            address: self.address,
            system: self.system,
            build: self.build.clone(),
        }
    }

    pub fn name(&self) -> &Name {
        &self.name
    }

    pub fn address(&self) -> Option<SocketAddr> {
        self.address
    }

    pub fn system(&self) -> System {
        self.system
    }

    pub fn build(&self) -> &Build {
        &self.build
    }

    pub fn at(&self) -> u64 {
        self.at
    }

    /// Whether `device` said this, signing it with its key, and its address, if it has one, is
    /// one `admits` takes.
    pub fn holds_for(&self, device: &DeviceId, admits: &dyn Fn(IpAddr) -> bool) -> bool {
        self.address.is_none_or(|address| admits(address.ip()))
            && device.verifies(&message(device, self), &self.signature)
    }

    /// Whether this sighting wins over `other`: the later, and between two of the same time
    /// the greater, so every copy picks the same one.
    pub fn wins_over(&self, other: &Entry) -> bool {
        (self.at, &self.address, self.system, &self.build, &self.name)
            > (
                other.at,
                &other.address,
                other.system,
                &other.build,
                &other.name,
            )
    }
}

/// What a device signs of its entry: a fixed label, its key, the time, the address, the system,
/// the build and, last, the name. The time is 8 bytes big-endian; the address a byte for its kind,
/// 0 none, 4 IPv4 and 6 IPv6, then its bytes and its port, big-endian; the system a byte, 1 macOS,
/// 2 Linux and 3 iOS; the build its release and then its commit, each a byte for its length and
/// its bytes. The label is one no entry signed before entries said their build has, so none of
/// those is read as one of these, and every part before the name has a length of its own, so no
/// two entries share a message.
fn message(device: &DeviceId, entry: &Entry) -> Vec<u8> {
    let Entry {
        name,
        address,
        system,
        build,
        at,
        signature: _,
    } = entry;
    let mut out = Vec::with_capacity(256 + name.as_str().len());
    out.extend_from_slice(b"koyo pool entry with its build\0");
    out.extend_from_slice(device.as_bytes());
    out.extend_from_slice(&at.to_be_bytes());
    match address {
        None => out.push(0),
        Some(SocketAddr::V4(address)) => {
            out.push(4);
            out.extend_from_slice(&address.ip().octets());
            out.extend_from_slice(&address.port().to_be_bytes());
        }
        Some(SocketAddr::V6(address)) => {
            out.push(6);
            out.extend_from_slice(&address.ip().octets());
            out.extend_from_slice(&address.port().to_be_bytes());
        }
    }
    out.push(match system {
        System::MacOs => 1,
        System::Linux => 2,
        System::Ios => 3,
    });
    for part in [build.release.as_str(), build.commit.as_str()] {
        out.push(part.len() as u8);
        out.extend_from_slice(part.as_bytes());
    }
    out.extend_from_slice(name.as_str().as_bytes());
    out
}

/// Milliseconds since the Unix epoch, by this device's clock.
pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

/// A merge refused whole: the pool would hold more than [`MAX_KEYS`] keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Full;

impl fmt::Display for Full {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the pool would hold more than {MAX_KEYS} keys, its most")
    }
}

impl std::error::Error for Full {}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pool {
    pub(crate) added: BTreeMap<DeviceId, Entry>,
    pub(crate) removed: BTreeSet<DeviceId>,
}

impl Pool {
    /// A pool of one: `device` on itself.
    pub fn of_one(device: DeviceId, entry: Entry) -> Pool {
        Pool {
            added: BTreeMap::from([(device, entry)]),
            removed: BTreeSet::new(),
        }
    }

    pub fn is_member(&self, device: &DeviceId) -> bool {
        self.added.contains_key(device) && !self.removed.contains(device)
    }

    pub fn is_removed(&self, device: &DeviceId) -> bool {
        self.removed.contains(device)
    }

    /// The members, by key.
    pub fn members(&self) -> impl Iterator<Item = (&DeviceId, &Entry)> {
        self.added
            .iter()
            .filter(|(device, _)| !self.removed.contains(device))
    }

    /// The members' entry, if `device` is one.
    pub fn member(&self, device: &DeviceId) -> Option<&Entry> {
        self.added
            .get(device)
            .filter(|_| !self.removed.contains(device))
    }

    /// The entry of `device`, a member or one removed since.
    pub fn entry(&self, device: &DeviceId) -> Option<&Entry> {
        self.added.get(device)
    }

    /// Every device added, removed since or not, with its entry.
    pub fn entries(&self) -> impl Iterator<Item = (&DeviceId, &Entry)> {
        self.added.iter()
    }

    /// Every device removed.
    pub fn removed(&self) -> impl Iterator<Item = &DeviceId> {
        self.removed.iter()
    }

    /// How many keys the pool holds, added and removed together.
    pub fn keys(&self) -> usize {
        self.added.len()
            + self
                .removed
                .iter()
                .filter(|device| !self.added.contains_key(device))
                .count()
    }

    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty()
    }

    /// Takes `other` in, and returns what this copy didn't have: the change to pass on. Of its
    /// entries, takes each that is newer than the one held, signed by the key it sits under, at
    /// an address `admits` takes or none. Refused whole, and nothing taken, when the pool would
    /// hold more than [`MAX_KEYS`] keys.
    pub fn merge(&mut self, other: &Pool, admits: &dyn Fn(IpAddr) -> bool) -> Result<Pool, Full> {
        let mut change = Pool::default();
        for (device, entry) in &other.added {
            let newer = self
                .added
                .get(device)
                .is_none_or(|known| entry.wins_over(known));
            if newer && entry.holds_for(device, admits) {
                change.added.insert(*device, entry.clone());
            }
        }
        change.removed = other.removed.difference(&self.removed).copied().collect();
        let fresh: BTreeSet<&DeviceId> = change
            .added
            .keys()
            .chain(&change.removed)
            .filter(|device| !self.added.contains_key(device) && !self.removed.contains(device))
            .collect();
        if self.keys() + fresh.len() > MAX_KEYS {
            return Err(Full);
        }
        self.added.extend(
            change
                .added
                .iter()
                .map(|(device, entry)| (*device, entry.clone())),
        );
        self.removed.extend(change.removed.iter().copied());
        Ok(change)
    }

    /// Takes in `device`'s own word on itself; returns the change.
    pub fn see(
        &mut self,
        device: DeviceId,
        entry: Entry,
        admits: &dyn Fn(IpAddr) -> bool,
    ) -> Result<Pool, Full> {
        self.merge(&Pool::of_one(device, entry), admits)
    }

    /// Removes `device` for good; returns the change.
    pub fn remove(&mut self, device: DeviceId) -> Result<Pool, Full> {
        let removal = Pool {
            added: BTreeMap::new(),
            removed: BTreeSet::from([device]),
        };
        self.merge(&removal, &|_| false)
    }
}

#[cfg(test)]
pub(crate) mod tests;
