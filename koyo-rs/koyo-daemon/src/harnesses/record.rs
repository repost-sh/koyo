//! What a device of the pool records of each harness (`docs/hosts.md` 5.2): a record of kind
//! `harness` (`koyo_gateway_wire::kinds::HARNESS`), named `<device>/<harness>` ([`name`]), whose
//! value is a JSON object ([`Had`]): the harness as the device has it, with its version, and
//! bringing it to the pool's version, under way or stopped and why, for every harness it has
//! [`behind`] the pool's. The pool's version of
//! a harness is the newest any device has ([`pool_version`]); the device's gateway writes its own
//! records, and every window reads them all.

use std::cmp::Ordering;
use std::fmt::Display;

use serde::{Deserialize, Serialize};

use super::{Harness, compare, newest};

/// The name of `device`'s record of `harness`.
pub fn name(device: &impl Display, harness: Harness) -> String {
    format!("{device}/{}", harness.word())
}

/// The device and the harness a record's `name` is of, as [`name`] made it.
pub fn named(name: &str) -> Option<(&str, Harness)> {
    let (device, word) = name.split_once('/')?;
    Some((device, word.parse().ok()?))
}

/// The pool's version of `harness`: the newest of those `records`, each by its name, say their
/// devices have; `None` where none has it at a version of numbers.
pub fn pool_version<'a>(
    records: impl IntoIterator<Item = (&'a str, &'a Had)>,
    harness: Harness,
) -> Option<&'a str> {
    newest(
        (records.into_iter())
            .filter(|(name, _)| named(name).is_some_and(|(_, of)| of == harness))
            .filter_map(|(_, had)| had.version()),
    )
}

/// Whether a harness as a device has it, `installed`, is behind the pool's version `to`: missing,
/// or of an older version. One whose version can't be read, or isn't one of numbers, is never
/// taken for behind.
pub fn behind(installed: Option<&Installed>, to: &str) -> bool {
    match installed {
        None => true,
        Some(installed) => (installed.version.as_deref())
            .is_some_and(|version| compare(version, to) == Some(Ordering::Less)),
    }
}

/// What a device says of a harness.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Had {
    /// The harness there; `None` when it isn't installed.
    pub installed: Option<Installed>,
    /// Bringing it to the pool's version, under way or stopped; `None` when there's nothing to
    /// bring it to.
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

/// Bringing a harness to the pool's version, `to`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Bringing {
    /// Its installer runs.
    Installing { to: String },
    /// Its installer installs only its latest version, never one named.
    NoVersion { to: String },
    /// Its installer needs `program`, which the device's login `PATH` lacks.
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
            | Bringing::Needs { to, .. }
            | Bringing::Failed { to, .. } => to,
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
