//! Tailscale's interface (`docs/remote.md` 5.2): the one carrying an address in Tailscale's own
//! IPv6 range, `fd7a:115c:a1e0::/48`, found among the system's interfaces with nothing asked of
//! Tailscale. The gateway listens on that interface's tailnet addresses, the listener tied to
//! the interface itself, and hears only callers whose source is a tailnet address.

use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener};

use socket2::{Domain, Protocol, Socket, Type};

use super::interfaces::{self, Address};
use super::{Interface, Network, Place, listen_each, watch};

pub struct Tailscale;

impl Network for Tailscale {
    fn locate(&self) -> io::Result<Option<Place>> {
        Ok(place_among(&interfaces::list()?))
    }

    fn listen(&self, place: &Place, port: u16) -> io::Result<Vec<TcpListener>> {
        let interface = place.interface.as_ref().ok_or_else(|| {
            io::Error::other("Tailscale's addresses came without their interface")
        })?;
        listen_each(place, port, |address| listen_tied(interface, address))
    }

    fn admits(&self, source: IpAddr) -> bool {
        is_tailnet(source)
    }

    fn watch(&self, changed: Box<dyn Fn() + Send>) -> io::Result<()> {
        watch::spawn(changed)
    }
}

/// Whether `ip` is a tailnet address: in `100.64.0.0/10` or `fd7a:115c:a1e0::/48`.
pub fn is_tailnet(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_tailnet_v4(ip),
        IpAddr::V6(ip) => is_tailscale_v6(ip),
    }
}

fn is_tailnet_v4(ip: Ipv4Addr) -> bool {
    let [first, second, ..] = ip.octets();
    first == 100 && second & 0b1100_0000 == 64
}

fn is_tailscale_v6(ip: Ipv6Addr) -> bool {
    matches!(ip.segments(), [0xfd7a, 0x115c, 0xa1e0, ..])
}

/// Tailscale's interface among `addresses`: the first carrying an address of Tailscale's own
/// IPv6 range, with its tailnet addresses, IPv4 first. Its `100.64.0.0/10` address alone
/// wouldn't do: carriers hand out that range too.
pub fn place_among(addresses: &[Address]) -> Option<Place> {
    let interface = addresses
        .iter()
        .find(|address| matches!(address.ip, IpAddr::V6(ip) if is_tailscale_v6(ip)))?
        .interface
        .clone();
    let mut tailnet: Vec<IpAddr> = addresses
        .iter()
        .filter(|address| address.interface == interface && is_tailnet(address.ip))
        .map(|address| address.ip)
        .collect();
    tailnet.sort_by_key(|ip| (ip.is_ipv6(), *ip));
    tailnet.dedup();
    Some(Place {
        interface: Some(interface),
        addresses: tailnet,
    })
}

/// A listener on `address` that takes only what arrives on `interface`.
fn listen_tied(interface: &Interface, address: SocketAddr) -> io::Result<TcpListener> {
    let socket = Socket::new(
        Domain::for_address(address),
        Type::STREAM,
        Some(Protocol::TCP),
    )?;
    socket.set_reuse_address(true)?;
    if address.is_ipv6() {
        socket.set_only_v6(true)?;
    }
    tie(&socket, interface, address.ip())?;
    socket.bind(&address.into())?;
    socket.listen(128)?;
    Ok(socket.into())
}

/// `IP_BOUND_IF` (or `IPV6_BOUND_IF`) with the interface's index.
#[cfg(target_os = "macos")]
fn tie(socket: &Socket, interface: &Interface, ip: IpAddr) -> io::Result<()> {
    let index = std::num::NonZeroU32::new(interface.index)
        .ok_or_else(|| io::Error::other(format!("{} has no interface index", interface.name)))?;
    if ip.is_ipv4() {
        socket.bind_device_by_index_v4(Some(index))
    } else {
        socket.bind_device_by_index_v6(Some(index))
    }
}

/// `SO_BINDTODEVICE` with the interface's name, which needs no privilege on a socket not yet
/// bound since Linux 5.7.
#[cfg(target_os = "linux")]
fn tie(socket: &Socket, interface: &Interface, _ip: IpAddr) -> io::Result<()> {
    socket.bind_device(Some(interface.name.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(name: &str, index: u32, ip: &str) -> Address {
        Address {
            interface: Interface {
                name: name.to_owned(),
                index,
            },
            ip: ip.parse().unwrap(),
        }
    }

    #[test]
    fn the_interface_is_the_one_with_tailscales_own_ipv6_range() {
        let system = [
            on("lo0", 1, "127.0.0.1"),
            on("en0", 6, "192.168.1.20"),
            on("en0", 6, "fe80::1"),
            on("pdp_ip0", 9, "100.70.1.2"),
            on("utun4", 23, "fe80::2"),
            on("utun4", 23, "fd7a:115c:a1e0::7b01:6f2c"),
            on("utun4", 23, "100.101.102.103"),
        ];
        let place = place_among(&system).unwrap();
        assert_eq!(
            place.interface,
            Some(Interface {
                name: "utun4".into(),
                index: 23
            })
        );
        assert_eq!(
            place.addresses,
            vec![
                "100.101.102.103".parse::<IpAddr>().unwrap(),
                "fd7a:115c:a1e0::7b01:6f2c".parse().unwrap(),
            ]
        );
    }

    #[test]
    fn no_tailscale_range_is_no_place_even_with_a_carriers_100_64_address() {
        let system = [
            on("en0", 6, "192.168.1.20"),
            on("pdp_ip0", 9, "100.70.1.2"),
            on("utun2", 21, "fd7a:115d::1"),
        ];
        assert_eq!(place_among(&system), None);
    }

    #[test]
    fn a_tailnet_source_is_in_100_64_slash_10_or_fd7a_115c_a1e0_slash_48() {
        let tailnet = [
            "100.64.0.0",
            "100.101.102.103",
            "100.127.255.255",
            "fd7a:115c:a1e0::",
            "fd7a:115c:a1e0:ffff:ffff:ffff:ffff:ffff",
        ];
        let elsewhere = [
            "100.63.255.255",
            "100.128.0.0",
            "10.0.0.1",
            "127.0.0.1",
            "192.168.1.20",
            "fd7a:115c:a1e1::",
            "fd7a:115c:a0e0::1",
            "fe80::1",
            "::ffff:100.64.0.1",
        ];
        for ip in tailnet {
            assert!(is_tailnet(ip.parse().unwrap()), "{ip} wasn't heard");
        }
        for ip in elsewhere {
            assert!(!is_tailnet(ip.parse().unwrap()), "{ip} was heard");
        }
    }
}
