/// A chat open on a host.
public struct ChatKey: Hashable, Sendable {
    public let host: DeviceKey
    public let thread: String
}

extension ChatKey {
    /// How the drafts' file names the chat.
    var kept: String { "\(host.hex)/\(thread)" }
}
