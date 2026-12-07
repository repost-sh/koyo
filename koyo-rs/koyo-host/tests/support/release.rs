//! A release the tests make: a version's two programs, stand-ins, and the artifact that holds
//! them.

use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;

use sha2::{Digest as _, Sha256};

use super::program;

/// Writes a version's two programs into `folder`: Koyo's, whose `install` puts the version it's
/// in place as the real one does, and the agent host's, which says its usage.
pub fn programs(folder: &Path, version: &str) {
    let koyo = format!(
        "#!/bin/sh\n\
         [ \"$1\" = install ] || exit 2\n\
         here=$(cd \"$(dirname \"$0\")\" && pwd -P)\n\
         versions=$(dirname \"$here\")\n\
         [ \"$here\" = \"$versions/{version}\" ] || mv \"$here\" \"$versions/{version}\"\n\
         ln -sfn versions/{version} \"$(dirname \"$versions\")/current\"\n\
         echo 'Koyo {version} is installed.'\n"
    );
    let agent_host = "#!/bin/sh\necho 'usage: koyo-agent-host --dir <folder>' >&2\nexit 2\n";
    for (name, text) in [("koyo", koyo.as_str()), ("koyo-agent-host", agent_host)] {
        program::write(&folder.join(name), text);
    }
}

/// Packs the version folder `made` into the artifact `artifact`: its SHA-256 and what it weighs.
pub fn artifact(made: &Path, artifact: &Path) -> (String, u64) {
    let tar = Command::new("tar")
        .arg("-czf")
        .arg(artifact)
        .arg("-C")
        .arg(made)
        .args(["koyo", "koyo-agent-host"])
        .status()
        .unwrap();
    assert!(tar.success());
    let bytes = std::fs::read(artifact).unwrap();
    let mut sha256 = String::new();
    for byte in Sha256::digest(&bytes) {
        let _ = write!(sha256, "{byte:02x}");
    }
    (sha256, bytes.len() as u64)
}
