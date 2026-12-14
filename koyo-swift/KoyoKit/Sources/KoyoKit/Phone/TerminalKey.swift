/// A terminal attached on a host.
public struct TerminalKey: Hashable, Sendable {
    public let host: DeviceKey
    public let terminal: String
}

extension TerminalFrame {
    /// The terminal it's a screen of.
    var key: TerminalKey { TerminalKey(host: host, terminal: terminal) }
}
