//! The service served in a client's own process (`in_process`), which a client's tests reach in
//! place of the daemon; built with the `testing` feature.

use std::io;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use koyo_gateway_control::GatewayDir;
use koyo_place::Layout;
use koyo_rpc::Origin;
use koyo_workspace_control::WorkspaceDir;

use crate::editor::Install;
use crate::agents::Agents;
use crate::config::Own;
use crate::host::Host;
use crate::rpc;
use crate::service::{Reach, Service};
use crate::store::Store;
use crate::terminals::Terminals;

/// The service of the folder `dir`, served in this process rather than as a daemon, to a client
/// of the same process: each call of what this gives back opens a connection to it, which its
/// server serves as the daemon's serves one. Its facts are this process's; its terminals the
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
) -> io::Result<impl Fn() -> io::Result<UnixStream> + Send + Sync + use<>> {
    let host = Host::read(dir).map_err(io::Error::other)?;
    std::fs::create_dir_all(dir.root())?;
    let store = Store::load(dir)?;
    let editor = Install::of(&own.program);
    let reach = Reach {
        terminals: Terminals::new(terminals, release.to_owned()),
        agents: Agents::new(agents, release.to_owned()),
        gateway,
        incus: PathBuf::from(koyo_incus::SOCKET),
        meminfo: PathBuf::from(crate::cloud::MEMINFO),
        layout: Layout::server(),
        own,
        editor,
    };
    let service = Service::new(release.to_owned(), host, store, reach)?;
    let server = rpc::server(&service)?;
    Ok(move || server.accepted().connect(Origin::Here))
}
