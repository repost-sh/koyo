//! Where the agent host keeps its files in a data folder (`docs/chat.md` 4.1): its folder, which
//! its clients start it in and reach it through, and what the machine runs there, which the host
//! and whatever finds a harness on the machine read (`harnesses`).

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
