//! The system's interfaces and their addresses, as `getifaddrs` lists them.

use std::ffi::CStr;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use super::Interface;

/// One address of one interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub interface: Interface,
    pub ip: IpAddr,
}

/// Every IPv4 and IPv6 address of every interface.
pub fn list() -> io::Result<Vec<Address>> {
    let mut first: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: `getifaddrs` writes the head of a list it allocates to the pointer given, a
    // local, and the list is freed below with `freeifaddrs`.
    if unsafe { libc::getifaddrs(&raw mut first) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut addresses = Vec::new();
    let mut at = first;
    while !at.is_null() {
        // SAFETY: `at` is an entry of the list `getifaddrs` gave, not yet freed.
        let entry = unsafe { &*at };
        if let Some(address) = address_of(entry) {
            addresses.push(address);
        }
        at = entry.ifa_next;
    }
    // SAFETY: the list `getifaddrs` gave, freed once; nothing read from it outlives this.
    unsafe { libc::freeifaddrs(first) };
    Ok(addresses)
}

/// The address an entry of the list carries, when it is an IP address.
fn address_of(entry: &libc::ifaddrs) -> Option<Address> {
    if entry.ifa_addr.is_null() || entry.ifa_name.is_null() {
        return None;
    }
    // SAFETY: a non-null `ifa_addr` points at a socket address whose family field is valid.
    let family = i32::from(unsafe { (*entry.ifa_addr).sa_family });
    let ip = match family {
        libc::AF_INET => {
            // SAFETY: an address of family `AF_INET` is a `sockaddr_in`.
            let v4 = unsafe { &*entry.ifa_addr.cast::<libc::sockaddr_in>() };
            IpAddr::V4(Ipv4Addr::from(u32::from_be(v4.sin_addr.s_addr)))
        }
        libc::AF_INET6 => {
            // SAFETY: an address of family `AF_INET6` is a `sockaddr_in6`.
            let v6 = unsafe { &*entry.ifa_addr.cast::<libc::sockaddr_in6>() };
            IpAddr::V6(Ipv6Addr::from(v6.sin6_addr.s6_addr))
        }
        _ => return None,
    };
    // SAFETY: a non-null `ifa_name` is the interface's name, ending in a zero byte.
    let name = unsafe { CStr::from_ptr(entry.ifa_name) };
    // SAFETY: `if_nametoindex` reads the name it's given, ending in a zero byte.
    let index = unsafe { libc::if_nametoindex(name.as_ptr()) };
    Some(Address {
        interface: Interface {
            name: name.to_string_lossy().into_owned(),
            index,
        },
        ip,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loopback_interface_is_listed() {
        let addresses = list().unwrap();
        assert!(
            addresses
                .iter()
                .any(|address| address.ip == IpAddr::V4(Ipv4Addr::LOCALHOST)
                    && address.interface.index != 0),
            "no 127.0.0.1 among {addresses:?}"
        );
    }
}
