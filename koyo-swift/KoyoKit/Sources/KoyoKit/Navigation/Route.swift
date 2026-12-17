import Foundation
import KoyoPhone
import KoyoWire

/// A chat a screen leads to: its id, and whether this phone just made it, which opens it ready
/// to type.
struct ChatRef: Hashable {
    let id: String
    let made: Bool
}

/// Where the home leads: a session's screen.
enum Route: Hashable {
    case chat(DeviceKey, ChatRef)
    case terminal(DeviceKey, TerminalRecord)

    /// The session whose screen it is.
    var session: SessionID {
        switch self {
        case .chat(let host, let chat): .chat(ChatKey(host: host, thread: chat.id))
        case .terminal(let host, let record):
            .terminal(TerminalKey(host: host, terminal: record.handle))
        }
    }
}
