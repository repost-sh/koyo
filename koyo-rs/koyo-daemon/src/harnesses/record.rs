//! What a device of the pool records of each harness (`docs/hosts.md` 5.2): a record of kind
//! `harness` (`koyo_gateway_wire::kinds::HARNESS`), named `<device>/<harness>` ([`name`]), whose
//! value is a JSON object ([`Had`]): the harness as the device has it, with its version, a main
//! machine of its own and a host of Koyo's copy; and on a host, bringing its copy to its main
//! machine's version, under way or stopped and why. A device that no longer has a harness records
//! it removed. The device's gateway writes its own records, a host's reading its main machine's,
//! and every window reads them all.

use std::fmt::Display;

use serde::{Deserialize, Serialize};

use super::{Harness, NotOnHosts};

/// The name of `device`'s record of `harness`.
pub fn name(device: &impl Display, harness: Harness) -> String {
    format!("{device}/{}", harness.word())
}

/// The device and the harness a record's `name` is of, as [`name`] made it.
pub fn named(name: &str) -> Option<(&str, Harness)> {
    let (device, word) = name.split_once('/')?;
    Some((device, word.parse().ok()?))
}

/// What a device says of a harness.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Had {
    /// The harness there; `None` when it isn't installed.
    pub installed: Option<Installed>,
    /// Bringing a host's copy to its main machine's version, under way or stopped; `None` when
    /// there's nothing to bring it to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bringing: Option<Bringing>,
}

/// A harness installed on a device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    /// Its version, `None` when it printed none.
    pub version: Option<String>,
}

/// Bringing a host's copy of a harness to its main machine's version, `to`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Bringing {
    /// Its installer runs.
    Installing { to: String },
    /// Its installer installs only its latest version, never one named: it isn't put on a host.
    NoVersion { to: String },
    /// Nothing keeps it from updating itself: it isn't put on a host.
    UpdatesItself { to: String },
    /// Its installer needs `program`, which the host's login `PATH` lacks.
    Needs { to: String, program: String },
    /// Its installer failed, saying `error`; it's run again later.
    Failed { to: String, error: String },
}

impl Bringing {
    /// The version it brings the harness to.
    pub fn to(&self) -> &str {
        match self {
            Bringing::Installing { to }
            | Bringing::NoVersion { to }
            | Bringing::UpdatesItself { to }
            | Bringing::Needs { to, .. }
            | Bringing::Failed { to, .. } => to,
        }
    }

    /// Why a harness at `to` isn't put on a host, as a host records it.
    pub fn not_on_hosts(why: NotOnHosts, to: String) -> Bringing {
        match why {
            NotOnHosts::NoVersion => Bringing::NoVersion { to },
            NotOnHosts::UpdatesItself => Bringing::UpdatesItself { to },
        }
    }
}

impl Had {
    /// Its version, when it's installed with one.
    pub fn version(&self) -> Option<&str> {
        self.installed.as_ref()?.version.as_deref()
    }

    /// It as a record's value.
    pub fn value(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    /// What a record's value `bytes` says; `None` for one no device wrote.
    pub fn of(bytes: &[u8]) -> Option<Had> {
        serde_json::from_slice(bytes).ok()
    }
}
