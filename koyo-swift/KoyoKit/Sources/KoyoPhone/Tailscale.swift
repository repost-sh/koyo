import Darwin
import Foundation
import Network

/// Whether this phone is on Tailscale, the network its hosts are reached over: while it's connected,
/// a tunnel of the phone's has an address of Tailscale's, and once it isn't, none has.
public enum Tailscale {
    /// The addresses Tailscale gives: 100.64.0.0/10, and its own range of IPv6. A mobile network may
    /// give a phone one of the former too, though not to a tunnel.
    static func gives(_ address: String) -> Bool {
        if let address = IPv4Address(address) {
            let bytes = address.rawValue
            return bytes[0] == 100 && (64...127).contains(bytes[1])
        }
        guard let address = IPv6Address(address) else { return false }
        return address.rawValue.starts(with: [0xfd, 0x7a, 0x11, 0x5c, 0xa1, 0xe0])
    }

    /// Whether a host at `address`, with its port, is reached over it.
    static func reaches(_ address: String) -> Bool {
        guard let port = address.lastIndex(of: ":") else { return false }
        let host = address[..<port].trimmingCharacters(in: ["[", "]"])
        return gives(host) || host.hasSuffix(".ts.net")
    }

    public static func isConnected() -> Bool {
        var first: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&first) == 0 else { return false }
        defer { freeifaddrs(first) }
        return sequence(first: first, next: { $0?.pointee.ifa_next }).lazy
            .compactMap { $0?.pointee }
            .contains { String(cString: $0.ifa_name).hasPrefix("utun") && $0.isGiven }
    }
}

extension ifaddrs {
    /// Whether this address of an interface's is one Tailscale gives.
    fileprivate var isGiven: Bool {
        guard let address = ifa_addr,
            [AF_INET, AF_INET6].contains(Int32(address.pointee.sa_family))
        else { return false }
        var name = [CChar](repeating: 0, count: Int(NI_MAXHOST))
        let length = socklen_t(address.pointee.sa_len)
        let failed = getnameinfo(
            address,
            length,
            &name,
            socklen_t(name.count),
            nil,
            0,
            NI_NUMERICHOST
        )
        let written = name.prefix { $0 != 0 }.map { UInt8(bitPattern: $0) }
        return failed == 0 && Tailscale.gives(String(decoding: written, as: UTF8.self))
    }
}
