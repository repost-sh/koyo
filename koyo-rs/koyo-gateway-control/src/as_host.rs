//! What this device is as a host (`docs/hosts.md` 5.2): the main machine it follows, as its own
//! record of the pool says (`koyo_gateway_wire::kinds::FOLLOWS`), and what a process started on
//! it is given of Koyo's copies there (`koyo_daemon::harnesses::CopiesGiven`), which follows from
//! that alone. The gateway keeps it in its folder as its record changes: written as the device
//! joins a pool from its command line, or follows another device, and gone only as it stops
//! following or leaves the pool, never as the gateway stops, starts or is updated. What finds a
//! harness on the machine reads it, Koyo's copies alone where there's one, and the terminal
//! daemon and the agent host give what it says to every process they start, beside the account
//! (`crate::start`). No file is a device that follows none, a host of no one.

use std::io;

use koyo_daemon::harnesses::CopiesGiven;
use serde::{Deserialize, Serialize};

use crate::DeviceId;
use crate::kept;
use crate::paths::GatewayDir;

/// A host: the main machine it follows, and what a process started on it is given of Koyo's
/// copies.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AsHost {
    pub main: DeviceId,
    pub given: CopiesGiven,
}

impl AsHost {
    /// What the gateway of `dir` keeps this device is as a host; none with no file.
    ///
    /// # Errors
    /// The file's read, or that it doesn't read.
    pub fn read(dir: &GatewayDir) -> io::Result<Option<AsHost>> {
        kept::load(&dir.as_host())
    }

    /// Keeps that this device is `host`, or no file for none.
    ///
    /// # Errors
    /// The file's write or removal.
    pub fn save(dir: &GatewayDir, host: Option<&AsHost>) -> io::Result<()> {
        let path = dir.as_host();
        match host {
            Some(host) => kept::save(&path, host),
            None => match std::fs::remove_file(&path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use koyo_daemon::harnesses::Copies;

    use super::*;

    #[test]
    fn a_host_reads_back_and_none_is_no_file() {
        let root = std::env::temp_dir().join(format!("koyo-as-host-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let dir = GatewayDir::at(&root);
        let host = AsHost {
            main: DeviceId::from_bytes([7; 32]),
            given: Copies::in_data(Path::new("/d")).given(),
        };
        let none = AsHost::read(&dir).unwrap();
        AsHost::save(&dir, Some(&host)).unwrap();
        let some = AsHost::read(&dir).unwrap();
        AsHost::save(&dir, None).unwrap();
        AsHost::save(&dir, None).unwrap();
        let gone = dir.as_host().exists();
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!((none, some, gone), (None, Some(host), false));
    }
}
