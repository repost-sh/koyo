//! How a daemon tells the service manager that started it that it's ready, once it listens:
//! systemd's readiness (`sd_notify`), `READY=1` sent to the datagram socket it names in
//! `NOTIFY_SOCKET` for a job that says it's ready (`Type=notify`), a path or, after `@`, an
//! abstract name. A daemon no manager waits to hear from, one a client started or one of a job
//! of another type, is given no socket, and tells nothing.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::net::{SocketAddr, UnixDatagram};

/// What the daemon tells the service manager it's ready on, if any manager waits to hear.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Readiness(Option<OsString>);

impl Readiness {
    /// The variable systemd names the socket in.
    pub const VARIABLE: &str = "NOTIFY_SOCKET";

    /// Told on `socket`, as `NOTIFY_SOCKET` names it; none waits to hear when it's `None`.
    pub fn of(socket: Option<OsString>) -> Readiness {
        Readiness(socket)
    }

    /// Tells the manager the daemon is ready, once it listens.
    pub fn ready(&self) -> io::Result<()> {
        let Some(socket) = &self.0 else {
            return Ok(());
        };
        let manager = address(socket)?;
        UnixDatagram::unbound()?.send_to_addr(b"READY=1", &manager)?;
        Ok(())
    }
}

/// The address `socket` names: a path, or after `@` an abstract name, which only Linux has.
fn address(socket: &OsStr) -> io::Result<SocketAddr> {
    match socket.as_bytes().strip_prefix(b"@") {
        #[cfg(target_os = "linux")]
        Some(name) => {
            use std::os::linux::net::SocketAddrExt as _;
            SocketAddr::from_abstract_name(name)
        }
        #[cfg(not(target_os = "linux"))]
        Some(_) => Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "an abstract socket is Linux's alone",
        )),
        None => SocketAddr::from_pathname(socket),
    }
}
