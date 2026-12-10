//! Where the agent host keeps its files in a data folder (`docs/chat.md` 4.1): its folder, which
//! its clients start it in and reach it through; what the machine runs there, which the host
//! and whatever finds a harness on the machine read (`harnesses`); and the usage its chats heard,
//! which the gateway records in the pool.

use std::path::{Path, PathBuf};

use crate::DaemonDir;

/// The host's folder in the data folder `data`, `agents`, and its files there.
pub fn dir(data: &Path) -> DaemonDir {
    DaemonDir::new(data.join("agents"), "host")
}

/// What the machine runs, which the host in `dir` reads as it starts and as it's asked to
/// (`machine.reload`): only someone on the machine writes it (`docs/remote.md` 6.5).
pub fn machine_file(dir: &DaemonDir) -> PathBuf {
    dir.root().join("machine.json")
}

/// The newest usage reading the host in `dir` heard of each of the pool's Claude accounts, from
/// its chats' replies, stamped with when it heard it: a JSON object of readings by the account's
/// email, each as the pool's records hold one (`koyo_accounts::pool::PoolUsage`). Only the host
/// writes it, whole, through a new file and a rename; the gateway reads it as it changes and
/// records each reading of an account the pool has, where it's newer than the pool's.
pub fn readings_file(dir: &DaemonDir) -> PathBuf {
    dir.root().join("readings.json")
}
