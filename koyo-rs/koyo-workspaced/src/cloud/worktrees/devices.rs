//! A container's devices beside its profile's (`docs/cloud.md` 3.3): the server's folders shared
//! into it read-only, at the server's own paths, so links between them resolve (F16), and its
//! door.
//!
//! - Koyo's install, whose `koyo` runs the watcher of the container's git, the CLI chats' reporter
//!   and the splice of `mcpServers`;
//! - the folders of Koyo's copies of the harnesses' programs (`docs/hosts.md` 5.2), made when
//!   missing, as a disk's source must be there;
//! - the server's repository of the project, which the container's own repository fetches from.
//!
//! Each is shifted to the container's users, so `koyo` there reads it as the server's `koyo`
//! does. The container's processes, Koyo's MCP server and the CLI chats' reporter, reach Koyo
//! through its door: a proxy Incus listens on in the container at `<data>/gateway/door.sock`
//! (`koyo_daemon::gateway::door`), and connects to the door the server's gateway keeps for the
//! container, `<data>/gateway/doors/<name>.sock`, which passes each call on as the container's.
//! A proxy listening in the container needs its folder there as it starts, so the folder is made
//! before Koyo starts the container ([`make_door_folder`]), whatever its environment held when
//! it was copied.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};

use koyo_daemon::harnesses::{Copies, copy, on_hosts};
use koyo_gateway_control::GatewayDir;
use koyo_incus::{Client, Config, Devices, Folder, IncusError};
use koyo_place::{GID, UID};

/// The device that shares the server's repository of the project.
pub const REPOSITORY: &str = "koyo-repository";
/// The device that is the container's door.
pub const DOOR: &str = "koyo-door";

/// What a container of the server's is given: where Koyo is installed, the server's data folder,
/// and the server's gateway, which keeps the container's door.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shared {
    pub install: PathBuf,
    pub data: PathBuf,
    pub gateway: GatewayDir,
}

/// The devices of the worktree's container `name`, of the project whose repository on the server
/// is `repository`. The harnesses' folders are made first where they're missing.
pub fn worktree(shared: &Shared, repository: &Path, name: &str) -> io::Result<Devices> {
    let mut devices = environment(repository);
    devices.insert("koyo-install".to_owned(), read_only(&shared.install));
    for folder in harness_folders(&shared.data) {
        std::fs::create_dir_all(&folder)?;
        let relative = folder.strip_prefix(Copies::in_data(&shared.data).root());
        let named = relative.unwrap_or(&folder).to_string_lossy().replace(['/', '.'], "-");
        devices.insert(format!("koyo-harness{named}"), read_only(&folder));
    }
    let listen = koyo_daemon::gateway::door(&shared.data);
    let proxy = [
        ("type", "proxy".to_owned()),
        ("bind", "container".to_owned()),
        ("listen", format!("unix:{}", listen.display())),
        ("connect", format!("unix:{}", shared.gateway.door(name).display())),
        ("uid", UID.to_string()),
        ("gid", GID.to_string()),
        ("mode", "0660".to_owned()),
    ];
    devices.insert(DOOR.to_owned(), settings(proxy));
    Ok(devices)
}

/// The devices of an environment's container, of the project whose repository on the server is
/// `repository`: that repository alone, which its own fetches the project's commits from.
pub fn environment(repository: &Path) -> Devices {
    Devices::from([(REPOSITORY.to_owned(), read_only(repository))])
}

/// The folders of Koyo's copies of the harnesses' programs in the data folder `data`: the
/// folder of each program, and each other folder a copy takes the place of.
fn harness_folders(data: &Path) -> BTreeSet<PathBuf> {
    let copies = Copies::in_data(data);
    let mut folders = BTreeSet::new();
    for harness in on_hosts() {
        let Ok(copy) = copy(harness) else {
            continue;
        };
        let program = copies.program(harness);
        for place in copies.programs(copy) {
            let folder = if Some(&place) == program.as_ref() {
                place.parent().map(Path::to_owned)
            } else {
                Some(place)
            };
            folders.extend(folder);
        }
    }
    folders
}

/// A disk that shares the server's `path` read-only at the same path, shifted to the container's
/// users.
fn read_only(path: &Path) -> Config {
    let path = path.to_string_lossy().into_owned();
    settings([
        ("type", "disk".to_owned()),
        ("source", path.clone()),
        ("path", path),
        ("readonly", "true".to_owned()),
        ("shift", "true".to_owned()),
    ])
}

fn settings<const N: usize>(pairs: [(&str, String); N]) -> Config {
    pairs
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
}

/// Makes, in the container `name`, the folder its door listens in, `<data>/gateway`, and each
/// folder above it that isn't there, as root's: the door's proxy can't listen without it.
///
/// # Errors
/// A folder Incus didn't make.
pub fn make_door_folder(client: &Client, name: &str, data: &Path) -> Result<(), IncusError> {
    let door = koyo_daemon::gateway::folder(data);
    let mut folders: Vec<&Path> = door.ancestors().filter(|folder| folder.parent().is_some()).collect();
    folders.reverse();
    for folder in folders {
        let path = folder.to_string_lossy();
        client.make_folder(name, &Folder { path: &path, uid: 0, gid: 0, mode: 0o755 })?;
    }
    Ok(())
}
