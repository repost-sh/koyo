import KoyoWire

extension Device {
    /// The symbol a device is drawn with by its system: a laptop for a Mac, a server for a Linux
    /// host, a phone for a phone.
    var glyph: String {
        switch system {
        case .macOS: "laptopcomputer"
        case .linux: "server.rack"
        case .iOS: "iphone"
        }
    }
}
