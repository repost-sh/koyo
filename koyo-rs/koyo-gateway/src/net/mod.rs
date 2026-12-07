//! Where the gateway listens and which callers it hears (`docs/remote.md` 5.2): Tailscale's
//! interface, which a gateway listens on, or loopback, which tests do.

mod interfaces;
mod tailscale;
mod watch;

#[cfg(target_os = "macos")]
pub use watch::read_on;

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener};

use crate::config::NetworkKind;

/// One network a gateway can listen on.
pub trait Network: Send + Sync {
    /// Where the gateway may listen now; `None` while the network isn't there.
    fn locate(&self) -> io::Result<Option<Place>>;

    /// Listeners on every address of `place`, at `port`; at `port` 0, all at the one port the
    /// system picks for the first.
    fn listen(&self, place: &Place, port: u16) -> io::Result<Vec<TcpListener>>;

    /// Whether a caller from `source` is heard at all.
    fn admits(&self, source: IpAddr) -> bool;

    /// Calls `changed`, from a thread of its own, whenever the system says its interfaces may
    /// have changed.
    fn watch(&self, changed: Box<dyn Fn() + Send>) -> io::Result<()>;
}

/// A place to listen: addresses, and the interface they're on when the listener is tied to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub interface: Option<Interface>,
    /// The address a code carries first.
    pub addresses: Vec<IpAddr>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Interface {
    pub name: String,
    pub index: u32,
}

pub fn open(kind: NetworkKind) -> Box<dyn Network> {
    match kind {
        NetworkKind::Tailscale => Box::new(tailscale::Tailscale),
        NetworkKind::Loopback => Box::new(Loopback),
    }
}

/// Binds each address of `place` with `bind`, the ones after the first at the port the first
/// got.
fn listen_each(
    place: &Place,
    mut port: u16,
    bind: impl Fn(SocketAddr) -> io::Result<TcpListener>,
) -> io::Result<Vec<TcpListener>> {
    let mut listeners = Vec::with_capacity(place.addresses.len());
    for ip in &place.addresses {
        let listener = bind(SocketAddr::new(*ip, port))?;
        port = listener.local_addr()?.port();
        listeners.push(listener);
    }
    Ok(listeners)
}

/// 127.0.0.1, always there, hearing only this machine.
pub struct Loopback;

impl Network for Loopback {
    fn locate(&self) -> io::Result<Option<Place>> {
        Ok(Some(Place {
            interface: None,
            addresses: vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
        }))
    }

    fn listen(&self, place: &Place, port: u16) -> io::Result<Vec<TcpListener>> {
        listen_each(place, port, TcpListener::bind)
    }

    fn admits(&self, source: IpAddr) -> bool {
        source.is_loopback()
    }

    fn watch(&self, _changed: Box<dyn Fn() + Send>) -> io::Result<()> {
        Ok(())
    }
}
