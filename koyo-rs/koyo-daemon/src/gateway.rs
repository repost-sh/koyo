//! The gateway's folder in Koyo's data folder, and where a Cloud worktree's container finds its
//! door to Koyo (`docs/cloud.md`): that folder holds `door.sock` in a container, which the
//! container's proxy device connects to the door the server's gateway keeps for that container. A
//! container's processes, Koyo's MCP server and a CLI chat's reporter, reach the server through it
//! alone.

use std::path::{Path, PathBuf};

/// The gateway's folder in the data folder `data`.
pub fn folder(data: &Path) -> PathBuf {
    data.join("gateway")
}

/// The door of a container whose processes are told the data folder `data`: `door.sock` in the
/// gateway's folder there ([`folder`]).
pub fn door(data: &Path) -> PathBuf {
    folder(data).join("door.sock")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_containers_door_is_in_the_gateways_folder_of_its_data_folder() {
        assert_eq!(
            door(Path::new("/data")),
            PathBuf::from("/data/gateway/door.sock")
        );
    }
}
