import Foundation

/// A chat or a terminal open on a host, as its host's list says it: what every device shares
/// (D13), what the home lists, a chat a tab shows or a terminal, and what a session's screen heads.
package enum Session: Decodable, Hashable, Sendable {
    case chat(host: DeviceKey, ThreadSummary)
    case terminal(host: DeviceKey, TerminalSummary)

    private struct Chat: Decodable {
        let host: DeviceKey
        let thread: ThreadSummary
    }

    private struct Terminal: Decodable {
        let host: DeviceKey
        let terminal: TerminalSummary
    }

    package init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        switch tagged.name {
        case "chat":
            let fields = try tagged.value(Chat.self)
            self = .chat(host: fields.host, fields.thread)
        case "terminal":
            let fields = try tagged.value(Terminal.self)
            self = .terminal(host: fields.host, fields.terminal)
        default: throw tagged.unknown("session")
        }
    }

    /// The host it's open on.
    package var host: DeviceKey {
        switch self {
        case .chat(let host, _), .terminal(let host, _): host
        }
    }
}
