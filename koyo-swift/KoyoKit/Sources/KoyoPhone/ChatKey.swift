import KoyoWire

/// A chat open on a host.
package struct ChatKey: Hashable, Sendable, Identifiable {
    package let host: DeviceKey
    package let thread: String

    package var id: ChatKey { self }

    package init(host: DeviceKey, thread: String) {
        self.host = host
        self.thread = thread
    }
}

extension ChatKey {
    /// How the drafts' file names the chat.
    var kept: String { "\(host.hex)/\(thread)" }
}
