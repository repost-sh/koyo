//! The pool, its entries and the build each says.

use koyo_proto::pool::v1 as pb;
use koyo_rpc::call::{Invalid, required};

use super::{address, bounded, device, key_bytes, known, signature};
use crate::pool::{Entry, Pool};
use crate::system::System;
use crate::text::Build;

impl From<System> for pb::System {
    fn from(system: System) -> Self {
        match system {
            System::MacOs => pb::System::Macos,
            System::Linux => pb::System::Linux,
            System::Ios => pb::System::Ios,
        }
    }
}

/// The system the wire numbers `number`.
pub(super) fn system(number: i32) -> Result<System, Invalid> {
    known(number, "the system", |number| {
        match pb::System::try_from(number).ok()? {
            pb::System::Macos => Some(System::MacOs),
            pb::System::Linux => Some(System::Linux),
            pb::System::Ios => Some(System::Ios),
            pb::System::Unspecified => None,
        }
    })
}

impl From<Build> for pb::Build {
    fn from(build: Build) -> Self {
        pb::Build {
            release: build.release.to_string(),
            commit: build.commit.to_string(),
        }
    }
}

impl TryFrom<pb::Build> for Build {
    type Error = Invalid;

    fn try_from(build: pb::Build) -> Result<Self, Invalid> {
        Ok(Build {
            release: bounded(build.release)?,
            commit: bounded(build.commit)?,
        })
    }
}

impl From<Entry> for pb::Entry {
    fn from(entry: Entry) -> Self {
        pb::Entry {
            name: entry.name.to_string(),
            address: entry.address.map(|address| address.to_string()),
            system: pb::System::from(entry.system).into(),
            build: Some(entry.build.into()),
            at: entry.at,
            signature: entry.signature.as_bytes().to_vec().into(),
        }
    }
}

impl TryFrom<pb::Entry> for Entry {
    type Error = Invalid;

    fn try_from(entry: pb::Entry) -> Result<Self, Invalid> {
        Ok(Entry {
            name: bounded(entry.name)?,
            address: entry.address.as_deref().map(address).transpose()?,
            system: system(entry.system)?,
            build: required(entry.build, "the entry's build")?.try_into()?,
            at: entry.at,
            signature: signature(&entry.signature)?,
        })
    }
}

impl From<Pool> for pb::Pool {
    fn from(pool: Pool) -> Self {
        pb::Pool {
            added: (pool.added.into_iter())
                .map(|(device, entry)| pb::Added {
                    device: key_bytes(&device),
                    entry: Some(entry.into()),
                })
                .collect(),
            removed: pool.removed.iter().map(key_bytes).collect(),
        }
    }
}

impl TryFrom<pb::Pool> for Pool {
    type Error = Invalid;

    fn try_from(wire: pb::Pool) -> Result<Self, Invalid> {
        let mut pool = Pool::default();
        for added in wire.added {
            let key = device(&added.device)?;
            let entry = required(added.entry, "an added device's entry")?.try_into()?;
            if pool.added.insert(key, entry).is_some() {
                return Err(Invalid(format!("{key} is added twice")));
            }
        }
        for removed in &wire.removed {
            pool.removed.insert(device(removed)?);
        }
        Ok(pool)
    }
}
