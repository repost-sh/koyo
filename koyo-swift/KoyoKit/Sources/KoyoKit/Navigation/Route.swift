import Foundation
import KoyoWire

/// A chat a screen leads to: its id and title, and whether this phone just made it, which opens
/// it ready to type.
struct ChatRef: Hashable {
    let id: String
    let title: String
    let made: Bool
}

/// Where the home leads: a session's screen, or the overview of the tabs.
enum Route: Hashable {
    case chat(DeviceKey, ChatRef)
    case terminal(DeviceKey, TerminalRecord)
    case overview
}
