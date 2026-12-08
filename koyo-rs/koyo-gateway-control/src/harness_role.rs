//! What a device is to the pool's harnesses (`docs/hosts.md` 5.2), which its gateway keeps in its
//! folder: a main machine, which records its harnesses' versions and listed files, once Koyo's
//! window on it showed a code for another device to join with, as only then can a host follow it;
//! a host, which follows the device whose code it joined with from its command line and keeps
//! Koyo's copies of that device's harnesses; or neither, as every device starts, which records and
//! installs nothing. The last of those acts holds. Removed from the pool, the gateway deletes the
//! file with its key. The gateway writes it; whatever finds a harness on the machine reads it.

use std::io;

use koyo_daemon::harnesses::Role;
use serde::{Deserialize, Serialize};

use crate::DeviceId;
use crate::kept;
use crate::paths::GatewayDir;

/// What a device is to the pool's harnesses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "camelCase")]
pub enum HarnessRole {
    /// It has neither shown a code in Koyo's window nor joined from its command line.
    #[default]
    Neither,
    /// A main machine: Koyo's window on it showed a code.
    Records,
    /// A host following `main`, whose code it joined with from its command line.
    Follows { main: DeviceId },
}

impl HarnessRole {
    /// How a harness is found on the device and what a process started there is given: Koyo's
    /// copies on a host, as a main machine finds and gives them on any other device.
    pub fn finding(self) -> Role {
        match self {
            HarnessRole::Follows { .. } => Role::Host,
            HarnessRole::Neither | HarnessRole::Records => Role::Main,
        }
    }

    /// What the device keeps of its harnesses: a main machine's own, a host's copies; nothing
    /// on a device that is neither.
    pub fn keeps(self) -> Option<Role> {
        match self {
            HarnessRole::Neither => None,
            HarnessRole::Records => Some(Role::Main),
            HarnessRole::Follows { .. } => Some(Role::Host),
        }
    }

    /// The main machine a host follows; none on any other device.
    pub fn main(self) -> Option<DeviceId> {
        match self {
            HarnessRole::Follows { main } => Some(main),
            HarnessRole::Neither | HarnessRole::Records => None,
        }
    }
}

/// The role the gateway of `dir` keeps; neither with no file.
///
/// # Errors
/// The file's read, or that it doesn't read.
pub fn read(dir: &GatewayDir) -> io::Result<HarnessRole> {
    kept::load(&dir.harness_role())
}

/// Keeps `role` in `dir`.
///
/// # Errors
/// The file's write.
pub fn save(dir: &GatewayDir, role: HarnessRole) -> io::Result<()> {
    kept::save(&dir.harness_role(), &role)
}
