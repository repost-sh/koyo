import KoyoWire

/// A terminal attached on a host.
package struct TerminalKey: Hashable, Sendable {
    package let host: DeviceKey
    package let terminal: String

    package init(host: DeviceKey, terminal: String) {
        self.host = host
        self.terminal = terminal
    }
}

extension TerminalFrame {
    /// The terminal it's a screen of.
    var key: TerminalKey { TerminalKey(host: host, terminal: terminal) }
}
