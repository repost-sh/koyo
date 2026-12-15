//! The system a device runs (`docs/cloud.md` 3.1): what it says of itself in its entry in the
//! pool, as a host says it in its facts and to a move's arrival. It's the build's, so a device
//! says its own and no other.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A system Koyo runs on: a computer's, macOS or Linux, or a phone's, iOS. Written as its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum System {
    #[serde(rename = "macOS")]
    MacOs,
    #[serde(rename = "Linux")]
    Linux,
    #[serde(rename = "iOS")]
    Ios,
}

impl System {
    /// The system this build runs on.
    #[cfg(target_os = "macos")]
    pub const THIS: System = System::MacOs;
    /// The system this build runs on.
    #[cfg(target_os = "linux")]
    pub const THIS: System = System::Linux;
    /// The system this build runs on.
    #[cfg(target_os = "ios")]
    pub const THIS: System = System::Ios;

    /// Whether a device that runs it is a server: Linux, which Cloud's containers and a server's
    /// Claude tokens are for.
    pub fn serves(self) -> bool {
        self == System::Linux
    }

    /// Its name: `macOS`, `Linux` or `iOS`.
    pub fn as_str(self) -> &'static str {
        match self {
            System::MacOs => "macOS",
            System::Linux => "Linux",
            System::Ios => "iOS",
        }
    }
}

impl fmt::Display for System {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
