//! The pool as this device's gateway shows it (`crate::gateway_feed`), on the network or not:
//! which hosts it has, by which a host that left it, as one removed from it, is known whether
//! remote access is on or off; and while it's on the network, this machine's key and name in it
//! and the hosts reached through it.

use std::collections::BTreeSet;

use gpui_kit::App;
use koyo_gateway_control::DeviceId;

use super::{Hosts, Member};
use crate::place::HostId;

/// The pool as the gateway shows it (`crate::gateway_feed`).
pub enum Pool {
    /// On the network, as remote access is on: this machine is the device `this`, by its key and
    /// its name, and the pool's other members that are hosts are `members`.
    On {
        this: (DeviceId, String),
        members: Vec<Member>,
    },
    /// On no network, as remote access is off: the keys of the pool's other members that are
    /// hosts, none of them reached.
    Off(BTreeSet<DeviceId>),
}

/// The gateway shows the pool as `pool`, none while it can't be reached (`crate::gateway_feed`):
/// on the network, this machine is the device it names and the pool's other hosts are the
/// registry's members; on no network, this machine has no key and there are no members, while
/// the pool still says which host left it (`Hosts::left_pool`).
pub fn follow_pool(cx: &mut App, pool: Option<Pool>) {
    let (keys, this, members) = match pool {
        Some(Pool::On { this, members }) => {
            let keys = members.iter().map(|member| member.key).collect();
            (Some(keys), Some(this), members)
        }
        Some(Pool::Off(keys)) => (Some(keys), None, Vec::new()),
        None => (None, None, Vec::new()),
    };
    let hosts = cx.global_mut::<Hosts>();
    hosts.pool = keys;
    hosts.name_this(this);
    hosts.set_members(members);
}

impl Hosts {
    /// Whether the host `id` left the pool: a member the gateway doesn't list while it shows the
    /// pool, on the network or not, as one removed from it is, its records gone with it. None did
    /// while the gateway shows no pool, as before it first answers or while it can't be reached.
    pub fn left_pool(&self, id: &HostId) -> bool {
        match (id, &self.pool) {
            (HostId::Member(key), Some(pool)) => !pool.contains(key),
            (HostId::Member(_), None) | (HostId::This, _) => false,
        }
    }
}
