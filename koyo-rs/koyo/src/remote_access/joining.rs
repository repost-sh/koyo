//! Who joined the pool, as the gateway's feed shows it: each device said once, from two of the
//! feed's snapshots under the same count of this device's own joins ([`super::Event::Joined`]);
//! and the member a code this Mac's gateway showed admitted, which the feed says by the code's id.

use koyo_gateway_control::{CodeId, DeviceId, Member, Snapshot};

use super::{RemoteAccess, Shown};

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

impl RemoteAccess {
    /// The member the code `code` admitted, as the feed last said, and whether it joined the
    /// pool with it; else it was a member already.
    pub fn admitted(&self, code: CodeId) -> Option<(&Member, bool)> {
        let Shown::On {
            members: Some(members),
            ..
        } = &self.shown
        else {
            return None;
        };
        let admitted = (self.admitted.iter()).find(|admitted| admitted.code == code)?;
        let member = (members.iter()).find(|member| member.device == admitted.device)?;
        Some((member, admitted.joined))
    }
}
