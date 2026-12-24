import KoyoWire

/// Why the hosts a screen is of are out of reach, and which they are: this phone isn't on
/// Tailscale, which they're reached over, or it is and they don't answer.
package struct Unreached: Equatable {
    package let hosts: [Device]
    package let withoutTailscale: Bool
}

extension Phone {
    /// Why `hosts` are out of reach: nil while one of them is connected, or may be again, as the
    /// phone calls it over a network that carries. Off Tailscale none may be, so that's known before
    /// a call has failed. A host set up again isn't out of reach: it's joined anew.
    package func unreached(_ hosts: [Device]) -> Unreached? {
        let off = hosts.filter { host in
            !onTailscale && host.address.map(Tailscale.reaches) == true
        }
        let out = hosts.filter { host in
            host.state == .offline || host.state == .reconnecting && off.contains(host)
        }
        guard !out.isEmpty, out.count == hosts.count else { return nil }
        return Unreached(hosts: out, withoutTailscale: !off.isEmpty)
    }
}
