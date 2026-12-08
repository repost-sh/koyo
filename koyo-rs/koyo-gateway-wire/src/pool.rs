//! The pool of the person's devices (`docs/remote.md` 4): two sets of keys that only grow, the
//! devices added and the devices removed. A member is one added and not removed; a removed key
//! is never a member again. Two copies merge by taking the union of both sets, whatever order
//! they meet in, so every host that hears every change agrees with no clock and no version.
//!
//! Each added device carries its entry: the name it gives itself, the system it runs and where
//! its gateway listens, as it last said, stamped by its own clock and signed by its own key.
//! Anyone may pass an entry on; only the device can make one, as a merge takes an entry only
//! where its signature verifies for the key it sits under. So the stamps of one device's entries
//! come from one clock, and the latest wins. Nor does a merge take an entry whose address the
//! network doesn't admit: a gateway calls no one off it.
//!
//! An entry a device signed before devices said their system says none, and holds as it was
//! signed, until the device renews it, as it does as it starts: the entry it says then has its
//! system, and wins over the one before.
//!
//! A pool holds at most [`MAX_KEYS`] keys, added and removed together, and a name at most
//! [`Name::MAX`] bytes, so the largest pool goes in one frame with more than half of it to
//! spare (`tests::the_largest_pool_fits_one_frame_twice_over`).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::device::{DeviceId, Signature, Signer};
use crate::system::System;
use crate::text::Name;

/// The most keys a pool holds, added and removed together: every device that ever joined it.
pub const MAX_KEYS: usize = 1024;

/// A device as it last described itself, signed by its key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Shown, never trusted.
    name: Name,
    /// Where its gateway listens; `None` for a phone, or a computer that hasn't listened yet.
    address: Option<SocketAddr>,
    /// The system it runs; `None` in an entry it signed before devices said their system.
    system: Option<System>,
    /// When it said so: milliseconds since the Unix epoch, by its own clock.
    at: u64,
    /// The device's signature of the rest ([`message`]).
    signature: Signature,
}

impl Entry {
    /// `signer`'s word on itself, running `system`.
    pub fn signed(
        signer: &dyn Signer,
        name: Name,
        address: Option<SocketAddr>,
        system: System,
        at: u64,
    ) -> Entry {
        let system = Some(system);
        let signature = signer.sign(&message(&signer.device(), &name, address, system, at));
        Entry {
            name,
            address,
            system,
            at,
            signature,
        }
    }

    /// `signer`'s word on itself, its name `name`, its address `address` and its system `system`:
    /// `last`, what it said before, while that says the same, so saying it again says nothing new;
    /// else signed anew, stamped later than `last`.
    pub fn renewed(
        signer: &dyn Signer,
        name: &Name,
        address: Option<SocketAddr>,
        system: System,
        last: Option<&Entry>,
    ) -> Entry {
        match last {
            Some(entry)
                if entry.name == *name
                    && entry.address == address
                    && entry.system == Some(system) =>
            {
                entry.clone()
            }
            _ => {
                let after = last.map_or(0, |entry| entry.at.saturating_add(1));
                Entry::signed(signer, name.clone(), address, system, now_ms().max(after))
            }
        }
    }

    pub fn name(&self) -> &Name {
        &self.name
    }

    pub fn address(&self) -> Option<SocketAddr> {
        self.address
    }

    /// The system it said it runs; `None` from an entry signed before devices said theirs.
    pub fn system(&self) -> Option<System> {
        self.system
    }

    pub fn at(&self) -> u64 {
        self.at
    }

    /// Whether `device` said this, signing it with its key, and its address, if it has one, is
    /// one `admits` takes.
    pub fn holds_for(&self, device: &DeviceId, admits: &dyn Fn(IpAddr) -> bool) -> bool {
        self.address.is_none_or(|address| admits(address.ip()))
            && device.verifies(
                &message(device, &self.name, self.address, self.system, self.at),
                &self.signature,
            )
    }

    /// Whether this sighting wins over `other`: the later, and between two of the same time
    /// the greater, so every copy picks the same one.
    pub fn wins_over(&self, other: &Entry) -> bool {
        (self.at, &self.address, self.system, &self.name)
            > (other.at, &other.address, other.system, &other.name)
    }
}

/// What a device signs of its entry: a fixed label, its key, the time, the address, the system
/// and, last, the name. The time is 8 bytes big-endian; the address a byte for its kind, 0 none,
/// 4 IPv4 and 6 IPv6, then its bytes and its port, big-endian; the system a byte, 1 macOS,
/// 2 Linux and 3 iOS, and nothing in an entry signed before devices said their system, whose
/// message is the one it was signed with. No name starts with such a byte, having no control
/// characters, so no two entries share a message.
fn message(
    device: &DeviceId,
    name: &Name,
    address: Option<SocketAddr>,
    system: Option<System>,
    at: u64,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(97 + name.as_str().len());
    out.extend_from_slice(b"koyo pool entry\0");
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
    if let Some(system) = system {
        out.push(match system {
            System::MacOs => 1,
            System::Linux => 2,
            System::Ios => 3,
        });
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
    added: BTreeMap<DeviceId, Entry>,
    removed: BTreeSet<DeviceId>,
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
mod tests;
