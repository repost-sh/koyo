//! What the phone says of itself: whether it is in a pool, and the pool's devices with the build
//! each runs and how each stands from here.

use std::collections::BTreeMap;
use std::net::SocketAddr;

use koyo_pool_api::{Build, DeviceId, Name, System};
use serde::{Deserialize, Serialize};

use crate::services::{Service, ServiceState};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// In no pool: it joins one with a code a host shows.
    Alone,
    /// A member: the pool's devices, as the hosts it reads it from last said, and how many times
    /// this phone joined a pool with a code since it started. A device that joined since the
    /// state before is one listed now and not then, under the same count; a state under another
    /// count lists the pool this phone's own join brought, which nothing joined: the app starts
    /// from it, as from the first. Equal or not is all the count says.
    Member { devices: Vec<Device>, joins: u64 },
    /// Out of the pool for good, removed by a member or having left: its pool is forgotten, and
    /// its key is never used again, as a removed key is never admitted again. To come back the
    /// app forgets the key and joins anew under a new one.
    Removed,
}

/// A device of the pool.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    /// Its key, which is its id.
    pub key: DeviceId,
    /// The name it gives itself: shown, never trusted.
    pub name: Name,
    /// Where its gateway listens, as it last said; `None` for a phone.
    pub address: Option<SocketAddr>,
    /// The build it runs, as it last said: a host whose services lack a call this phone makes
    /// runs one behind this phone's.
    pub build: Build,
    /// The system it runs, as its entry says: a Mac, a Linux server or a phone.
    pub system: System,
    pub state: DeviceState,
    /// How a host's services stand, those the phone asked something of.
    pub services: BTreeMap<Service, ServiceState>,
}

/// How a device stands from this phone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceState {
    /// This phone.
    ThisDevice,
    /// A host whose connection is up.
    Connected,
    /// A host this phone is dialing, since it started or since the host's connection ended, and
    /// hasn't yet failed to reach for long.
    Reconnecting,
    /// A host this phone couldn't reach the last time it dialed, and is dialing again.
    Offline,
    /// A host whose address another key answers at: it was set up again, and a device it comes
    /// back as is a new one, which this phone joins with its code. The network is fine. It stays
    /// so until a dial finds the key it had.
    SetUpAgain,
    /// A device that listens nowhere, another phone, which this one never calls.
    NotAHost,
}
