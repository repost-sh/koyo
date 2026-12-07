//! Being told when the system's interfaces change, so the gateway starts, stops or moves its
//! listener as Tailscale's interface comes, goes or changes address: a routing socket on macOS,
//! a netlink socket on Linux. Each wakes a thread of its own, which calls `changed`; what
//! changed is read again from the interfaces themselves. The thread reading a descriptor the
//! system writes to is [`read_on`], which the power source's notifications use too (`awake`).

use std::fs::File;
use std::io::{self, Read as _};
use std::os::fd::{FromRawFd as _, OwnedFd};

/// A message's type is its fourth byte on a routing socket, after its length and version.
#[cfg(target_os = "macos")]
const TYPE_AT: usize = 3;

/// Opens the routing socket and starts the thread that reads it.
#[cfg(target_os = "macos")]
pub fn spawn(changed: Box<dyn Fn() + Send>) -> io::Result<()> {
    // SAFETY: `socket` takes three integers and returns a new descriptor or -1.
    let fd = unsafe { libc::socket(libc::PF_ROUTE, libc::SOCK_RAW, libc::AF_UNSPEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` is the descriptor just opened, owned by nothing else.
    let socket = File::from(unsafe { OwnedFd::from_raw_fd(fd) });
    let addresses = |message: &[u8]| {
        message.get(TYPE_AT).is_some_and(|kind| {
            matches!(
                i32::from(*kind),
                libc::RTM_NEWADDR | libc::RTM_DELADDR | libc::RTM_IFINFO
            )
        })
    };
    read_on(
        "gateway-routes",
        "interface changes",
        socket,
        addresses,
        changed,
    )
}

/// Opens a netlink socket, joined to the groups that hear of links and of IPv4 and IPv6
/// addresses, and starts the thread that reads it.
#[cfg(target_os = "linux")]
pub fn spawn(changed: Box<dyn Fn() + Send>) -> io::Result<()> {
    // SAFETY: `socket` takes three integers and returns a new descriptor or -1.
    let fd = unsafe {
        libc::socket(
            libc::AF_NETLINK,
            libc::SOCK_RAW | libc::SOCK_CLOEXEC,
            libc::NETLINK_ROUTE,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` is the descriptor just opened, owned by nothing else.
    let socket = File::from(unsafe { OwnedFd::from_raw_fd(fd) });
    // SAFETY: a `sockaddr_nl` of zeroes is a valid one, its padding included.
    let mut address: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
    address.nl_family = libc::AF_NETLINK as libc::sa_family_t;
    address.nl_groups =
        (libc::RTMGRP_LINK | libc::RTMGRP_IPV4_IFADDR | libc::RTMGRP_IPV6_IFADDR) as u32;
    // SAFETY: `bind` reads `len` bytes of the address, the size of the `sockaddr_nl` it
    // points at; the descriptor is the socket's, open while `socket` is.
    let bound = unsafe {
        libc::bind(
            std::os::fd::AsRawFd::as_raw_fd(&socket),
            (&raw const address).cast(),
            size_of::<libc::sockaddr_nl>() as libc::socklen_t,
        )
    };
    if bound != 0 {
        return Err(io::Error::last_os_error());
    }
    read_on(
        "gateway-netlink",
        "interface changes",
        socket,
        |_| true,
        changed,
    )
}

/// Reads `socket`, which the system tells of `what`, on a thread named `name`, calling `changed`
/// for every message `matters`, and when the system says it dropped messages it couldn't queue.
pub fn read_on(
    name: &str,
    what: &'static str,
    mut socket: File,
    matters: impl Fn(&[u8]) -> bool + Send + 'static,
    changed: Box<dyn Fn() + Send>,
) -> io::Result<()> {
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || {
            let mut message = vec![0u8; 8192];
            loop {
                match socket.read(&mut message) {
                    Ok(0) => return,
                    Ok(len) => {
                        if matters(&message[..len]) {
                            changed();
                        }
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(error) if error.raw_os_error() == Some(libc::ENOBUFS) => changed(),
                    Err(error) => {
                        log::error!("no longer told of {what}: {error}");
                        return;
                    }
                }
            }
        })
        .map(drop)
}
