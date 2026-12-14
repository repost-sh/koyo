import Foundation

/// What the phone hands the app as it changes (`koyo_phone::Update`), as JSON; a terminal's
/// screen comes packed instead (`TerminalFrame`).
package enum Update: Decodable, Hashable, Sendable {
    case state(PhoneState)
    /// The pool's projects as one list, with the worktrees of each, as they are now: a host whose
    /// projects were followed listed them again or a project's worktrees, one added, removed or
    /// changed there by any device, or the host was removed.
    case projects([Project])
    /// A host's chats, watched since they were asked for, as they are now.
    case threads(host: DeviceKey, threads: [ThreadSummary])
    /// A host's terminals, followed since they were asked for, as they are now.
    case terminals(host: DeviceKey, terminals: [TerminalSummary])
    /// An open chat, as it is now.
    case thread(host: DeviceKey, view: ThreadView)
    /// An attached terminal's connection ended, and it takes no keys until it's attached again,
    /// or it was.
    case terminalLink(host: DeviceKey, terminal: String, attached: Bool)
    /// An attached terminal was closed on its host, by any device (D13).
    case terminalClosed(host: DeviceKey, terminal: String)

    private struct Thread: Decodable {
        let host: DeviceKey
        let thread: ThreadView
    }
    private struct Threads: Decodable {
        let host: DeviceKey
        let threads: [ThreadSummary]
    }
    private struct Terminals: Decodable {
        let host: DeviceKey
        let terminals: [TerminalSummary]
    }
    private struct Link: Decodable {
        let host: DeviceKey
        let terminal: String
        let attached: Bool
    }
    private struct Closed: Decodable {
        let host: DeviceKey
        let terminal: String
    }

    package init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        switch tagged.name {
        case "state": self = .state(try tagged.value())
        case "projects": self = .projects(try tagged.value())
        case "threads":
            let fields = try tagged.value(Threads.self)
            self = .threads(host: fields.host, threads: fields.threads)
        case "terminals":
            let fields = try tagged.value(Terminals.self)
            self = .terminals(host: fields.host, terminals: fields.terminals)
        case "thread":
            let fields = try tagged.value(Thread.self)
            self = .thread(host: fields.host, view: fields.thread)
        case "terminal_link":
            let fields = try tagged.value(Link.self)
            self = .terminalLink(
                host: fields.host,
                terminal: fields.terminal,
                attached: fields.attached
            )
        case "terminal_closed":
            let fields = try tagged.value(Closed.self)
            self = .terminalClosed(host: fields.host, terminal: fields.terminal)
        default: throw tagged.unknown("update")
        }
    }
}
