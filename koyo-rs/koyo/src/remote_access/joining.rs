//! Who joined the pool, as the gateway's feed shows it: each device said once, from two of the
//! feed's snapshots under the same count of this device's own joins ([`super::Event::Joined`]).

use koyo_gateway_control::{DeviceId, Member, Snapshot};

/// The pool's devices as a snapshot of the feed listed them, with the count of this device's
/// own joins they came under: what the next snapshot is compared with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    joins: u64,
    devices: Vec<DeviceId>,
}

impl Listing {
    pub fn of(snapshot: &Snapshot) -> Listing {
        Listing {
            joins: snapshot.joins,
            devices: (snapshot.members.iter())
                .map(|member| member.device)
                .collect(),
        }
    }
}

/// The devices `now` lists that `before` didn't, under the same count of this device's own
/// joins, each to be said once. None before the first, none under another count, which lists
/// the pool this device's own join brought, and never this device.
pub fn joined(before: Option<&Listing>, now: &Snapshot) -> Vec<Member> {
    let Some(before) = before.filter(|before| before.joins == now.joins) else {
        return Vec::new();
    };
    (now.members.iter())
        .filter(|member| !member.this_device && !before.devices.contains(&member.device))
        .cloned()
        .collect()
}

/// What's said as `member` joins the pool: "Felipe's iPhone joined your devices.".
pub fn joining(member: &Member) -> String {
    format!("{} joined your devices.", member.name)
}
