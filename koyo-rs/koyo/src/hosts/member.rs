//! A member of the pool as the hosts registry takes it from the gateway's feed: its name and
//! system, whether the gateway is connected to it, and a connector for each of its daemons.

use std::io;

use koyo_gateway_control::{DeviceId, System};
use koyo_rpc::channel::Ended;
use tonic::transport::Channel;

/// Reaches one of a member's daemons: a channel to it through the gateway's hosts socket
/// (`koyo_gateway_control::to_host`), and the end of that channel's connection, which the app's
/// client of the daemon is made on again each time it connects.
pub type Connector = Box<dyn Fn() -> io::Result<(Channel, Ended)> + Send + Sync>;

/// One of a member's daemons, whose connections tell how its link stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Daemon {
    Terminals,
    Chats,
    Workspace,
}

/// One of the pool's other members that is a host, as the gateway lists it, with a connector for
/// each of its daemons.
pub struct Member {
    pub key: DeviceId,
    pub name: String,
    /// The system it said it runs, which the pool keeps while it's away.
    pub system: System,
    /// Whether this device's gateway has a connection to its gateway.
    pub connected: bool,
    pub terminals: Connector,
    pub chats: Connector,
    pub workspace: Connector,
}

#[cfg(test)]
impl Member {
    /// The member `key`, called `name`, a Mac none of whose daemons can be reached, as a test's.
    pub fn unreachable(key: DeviceId, name: &str) -> Member {
        use std::io::{Error, ErrorKind};
        let refused = || Error::new(ErrorKind::ConnectionRefused, "nobody listens");
        Member {
            key,
            name: name.to_owned(),
            system: System::MacOs,
            connected: false,
            terminals: Box::new(move || Err(refused())),
            chats: Box::new(move || Err(refused())),
            workspace: Box::new(move || Err(refused())),
        }
    }
}

/// A connector of a test's stand-in, a channel over each pipe `connect` opens to it.
#[cfg(test)]
pub fn over_pipes(
    connect: impl Fn() -> io::Result<std::os::unix::net::UnixStream> + Send + Sync + 'static,
) -> Connector {
    Box::new(move || {
        let pipe = connect()?;
        let channel = koyo_rpc::runtime()?.block_on(koyo_rpc::channel::on(pipe));
        channel.map_err(io::Error::other)
    })
}
