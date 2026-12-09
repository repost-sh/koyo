//! Cloud on a host (`docs/cloud.md` 3.1): Incus's version, Koyo's storage pool, and whether the
//! host is ready for Cloud, as `host.facts` says it and `cloud.follow` follows it. The wire
//! carries each step and reason alone; each client words them (`crate::words`).

use serde::{Deserialize, Serialize};

/// Cloud on the host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cloud {
    /// Incus's version, as Incus says it: `6.0.4`; none until Incus has answered.
    pub incus: Option<String>,
    /// Koyo's storage pool, once it's made or found.
    pub pool: Option<Pool>,
    pub readiness: Readiness,
}

/// Koyo's storage pool: its size and the space free in it, in bytes, as the host last read
/// them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pool {
    pub size: u64,
    pub free: u64,
}

/// Whether the host is ready for Cloud.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Readiness {
    /// Worktrees can be made there, each in a container.
    Ready,
    /// Being prepared: the steps it took, `done`, in order, then the one it's at, `step`; none
    /// while it reads Incus, makes what takes no time worth saying, or is between two steps. A
    /// step it needn't take, as storage the host has already, is never said.
    Preparing { done: Vec<Step>, step: Option<Step> },
    /// Not ready, and why: the steps the preparation took, `done`, and the one it failed at,
    /// `failed`; none where it failed outside the steps, as on a host that isn't Linux, has no
    /// Incus, or has no disk or memory to give.
    NotReady {
        reason: Unready,
        done: Vec<Step>,
        failed: Option<Step>,
    },
}

/// A step of the host's preparation worth saying (`docs/cloud.md` 6.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Step {
    /// Making Koyo's storage pool, of `size` bytes, leaving `left` bytes of the disk to the
    /// system.
    Storage { size: u64, left: u64 },
    /// Checking that containers get a network.
    Network,
    /// Building the base every container is made from.
    Base,
}

/// Why the host isn't ready for Cloud.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Unready {
    /// The host isn't Linux: Cloud runs on Linux servers (`docs/cloud.md` C2).
    NotLinux,
    /// Nothing is at Incus's socket: Incus isn't installed, or isn't running.
    NoIncus,
    /// Incus's socket refuses Koyo's user, which isn't in the group `incus-admin`.
    NotAllowed,
    /// The disk Incus keeps its files on has `free` bytes free, of which Koyo leaves `keeps` to
    /// the system: nothing is left for its storage pool.
    NoSpace { free: u64, keeps: u64 },
    /// The machine has `total` bytes of memory, of which Koyo leaves `keeps` to the system:
    /// nothing is left for its containers.
    NoMemory { total: u64, keeps: u64 },
    /// A container on the bridge `bridge` failed the network check at `failed`.
    NoNetwork { bridge: String, failed: Check },
    /// A step failed, in Incus's words or the base recipe's.
    Failed { detail: String },
}

/// What the network check proves a container on Koyo's bridge gets, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Check {
    /// An IPv4 address, from the host on the bridge.
    Address,
    /// A name resolved, through the host on the bridge.
    Name,
    /// A connection out over HTTPS.
    Https,
}
