//! The service served in a client's own process (`in_process`), which a client's tests reach in
//! place of the daemon; built with the `testing` feature.

use std::io;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use koyo_gateway_control::GatewayDir;
use koyo_place::Layout;
use koyo_workspace_control::WorkspaceDir;

use crate::agents::Agents;
use crate::config::Own;
use crate::connection;
use crate::host::Host;
use crate::service::{Reach, Service};
use crate::store::Store;
use crate::terminals::Terminals;

/// The service of the folder `dir`, served in this process rather than as a daemon, to a client
/// of the same process: each call of what this gives back opens a connection to it, served on a
/// thread of its own, as the daemon serves one. Its facts are this process's; its terminals the
/// daemon listening at `terminals`, if one does; its chats the agent host listening at `agents`;
/// its gateway the one in `gateway`, if one runs; its Incus the host's own; and the pipe of a
/// fetch to it `own` run again.
/// What a client's tests reach in place of the daemon, which neither claims the folder nor takes
/// the process's signals or log.
pub fn in_process(
    dir: &WorkspaceDir,
    (terminals, agents, gateway): (PathBuf, PathBuf, GatewayDir),
    own: Own,
    release: &str,
) -> io::Result<impl Fn() -> io::Result<UnixStream> + Send + Sync + 'static> {
    let host = Host::read(dir).map_err(io::Error::other)?;
    std::fs::create_dir_all(dir.root())?;
    let store = Store::load(dir)?;
    let reach = Reach {
        terminals: Terminals::new(terminals, release.to_owned()),
        agents: Agents::new(agents, release.to_owned()),
        gateway,
        incus: PathBuf::from(koyo_incus::SOCKET),
        meminfo: PathBuf::from(crate::cloud::MEMINFO),
        layout: Layout::server(),
        own,
    };
    let service = Service::new(release.to_owned(), host, store, reach)?;
    let next = AtomicU64::new(0);
    Ok(move || {
        let (client, served) = UnixStream::pair()?;
        connection::spawn(&service, served, next.fetch_add(1, Ordering::Relaxed) + 1)?;
        Ok(client)
    })
}
