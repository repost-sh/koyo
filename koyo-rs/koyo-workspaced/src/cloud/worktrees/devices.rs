//! A container's devices beside its profile's (`docs/cloud.md` 3.3): the server's folders shared
//! into it read-only, at the server's own paths, so links between them resolve (F16), and the
//! socket its CLI chats report on.
//!
//! - Koyo's install, whose `koyo` runs the watcher of the container's git, the CLI chats' reporter
//!   and the splice of `mcpServers`;
//! - the folders of Koyo's copies of the harnesses' programs (`docs/hosts.md` 5.2), made when
//!   missing, as a disk's source must be there;
//! - the server's repository of the project, which the container's own repository fetches from.
//!
//! Each is shifted to the container's users, so `koyo` there reads it as the server's `koyo`
//! does. The container's door, through which its CLI chats report and its chats reach Koyo's
//! tools, is a proxy Incus listens on in the container where the layout puts it
//! ([`Layout::door`]: on a server the agent host's own socket's path, `<data>/agents/host.sock`)
//! and connects to the container's own socket on the server, `<data>/agents/containers/<name>.sock`,
//! where the agent host serves that container's chats alone.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};

use koyo_daemon::harnesses::{Copies, Harness};
use koyo_incus::{Config, Devices};
use koyo_place::{GID, Layout, UID};

/// The device that shares the server's repository of the project.
pub const REPOSITORY: &str = "koyo-repository";
/// The container's door ([`door_device`]).
pub const DOOR: &str = "koyo-reports";

/// What a container of the server's is given: where Koyo is installed, and the server's data
/// folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shared {
    pub install: PathBuf,
    pub data: PathBuf,
}

/// The devices of the worktree's container `name`, laid out as `layout` says, of the project whose
/// repository on the server is `repository`. The harnesses' folders are made first where they're
/// missing.
pub fn worktree(
    shared: &Shared,
    layout: &Layout,
    repository: &Path,
    name: &str,
) -> io::Result<Devices> {
    let mut devices = environment(repository);
    devices.insert("koyo-install".to_owned(), read_only(&shared.install));
    for folder in harness_folders(&shared.data) {
        std::fs::create_dir_all(&folder)?;
        let relative = folder.strip_prefix(Copies::in_data(&shared.data).root());
        let named = relative.unwrap_or(&folder).to_string_lossy().replace(['/', '.'], "-");
        devices.insert(format!("koyo-harness{named}"), read_only(&folder));
    }
    devices.insert(DOOR.to_owned(), door_device(layout, &shared.data, name));
    Ok(devices)
}

/// The door of the container `name`, laid out as `layout` says, of a server whose Koyo keeps its
/// data in `data`: a proxy Incus listens on in the container at its door ([`Layout::door`]), for
/// the container's user, and connects to the container's own socket on the server,
/// `<data>/agents/containers/<name>.sock`, where the agent host serves that container's chats
/// alone.
pub fn door_device(layout: &Layout, data: &Path, name: &str) -> Config {
    let agents = koyo_daemon::agent_host::dir(data);
    let connect = agents.root().join("containers").join(format!("{name}.sock"));
    settings([
        ("type", "proxy".to_owned()),
        ("bind", "container".to_owned()),
        ("listen", format!("unix:{}", layout.door(name, data).display())),
        ("connect", format!("unix:{}", connect.display())),
        ("uid", UID.to_string()),
        ("gid", GID.to_string()),
        ("mode", "0660".to_owned()),
    ])
}

/// The devices of an environment's container, of the project whose repository on the server is
/// `repository`: that repository alone, which its own fetches the project's commits from.
pub fn environment(repository: &Path) -> Devices {
    Devices::from([(REPOSITORY.to_owned(), read_only(repository))])
}

/// The folder of the agent host's sockets on the server, which an environment's container makes
/// for its copies, as the proxy of their CLI chats' reports listens there.
pub fn agents(data: &Path) -> PathBuf {
    koyo_daemon::agent_host::dir(data).root().to_owned()
}

/// The folders of Koyo's copies of the harnesses' programs in the data folder `data`: the
/// folder of each program, and each other folder a copy takes the place of.
fn harness_folders(data: &Path) -> BTreeSet<PathBuf> {
    let copies = Copies::in_data(data);
    let mut folders = BTreeSet::new();
    for harness in Harness::on_hosts() {
        let Ok(copy) = harness.copy() else {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_containers_door_is_where_its_layout_puts_it() {
        let data = Path::new("/var/lib/koyo/data");
        let server = door_device(&Layout::server(), data, "web");
        assert_eq!(server["listen"], "unix:/var/lib/koyo/data/agents/host.sock");
        assert_eq!(server["connect"], "unix:/var/lib/koyo/data/agents/containers/web.sock");
        let doors = Layout {
            doors: Some("/srv/scratch/doors".to_owned()),
            ..Layout::server()
        };
        let stand_in = door_device(&doors, data, "web");
        assert_eq!(stand_in["listen"], "unix:/srv/scratch/doors/web.sock");
        assert_eq!(stand_in["connect"], server["connect"]);
    }
}
