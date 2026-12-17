import Foundation
import KoyoPhone
import KoyoWire

/// What a session is: a chat or a terminal.
enum SessionKind: Hashable, Sendable {
    case chat
    case terminal

    /// The symbol a menu names it with.
    var symbol: String {
        switch self {
        case .chat: "bubble.left"
        case .terminal: "apple.terminal"
        }
    }
}

/// Which session: a chat or a terminal on its host.
package enum SessionID: Hashable, Sendable {
    case chat(ChatKey)
    case terminal(TerminalKey)

    /// The host it's open on.
    var host: DeviceKey {
        switch self {
        case .chat(let key): key.host
        case .terminal(let key): key.host
        }
    }
}

/// A chat or a terminal open on a host, as its host's list says it: what every device shares
/// (D13), and what the home lists, the switcher draws as a card and a session's screen heads.
package enum Session: Hashable, Identifiable, Sendable {
    case chat(host: DeviceKey, ThreadSummary)
    case terminal(host: DeviceKey, TerminalSummary)

    package var id: SessionID {
        switch self {
        case .chat(let host, let thread): .chat(ChatKey(host: host, thread: thread.id))
        case .terminal(let host, let terminal):
            .terminal(TerminalKey(host: host, terminal: terminal.record.handle))
        }
    }

    package var host: DeviceKey {
        switch self {
        case .chat(let host, _), .terminal(let host, _): host
        }
    }

    /// The chat key if this session is a chat; nil for a terminal.
    var chatKey: ChatKey? {
        if case .chat(let key) = id { key } else { nil }
    }

    /// Whether it's a chat or a terminal.
    var kind: SessionKind {
        switch self {
        case .chat: .chat
        case .terminal: .terminal
        }
    }

    /// What its badge shows.
    var badge: SessionBadge.Kind {
        switch self {
        case .chat(_, let thread): .chat(provider: thread.provider)
        case .terminal(_, let terminal):
            terminal.record.chat.map { .chat(provider: $0.provider) } ?? .terminal
        }
    }

    /// What it's called, as Rex calls it: a chat's title; a terminal's name, its program unless
    /// a person named it, not the title its program gives itself.
    var title: String {
        switch self {
        case .chat(_, let thread): Words.chatTitle(thread.title)
        case .terminal(_, let terminal): terminal.record.name
        }
    }

    /// What's said after its title, quieter: the folder a terminal works in; nothing for a chat.
    var place: String {
        switch self {
        case .chat: ""
        case .terminal(_, let terminal): Words.folder(terminal.record.cwd)
        }
    }

    /// Whether something ended in it since a person last looked: a chat's turn.
    var unread: Bool {
        switch self {
        case .chat(_, let thread): thread.unread
        case .terminal: false
        }
    }

    /// How it stands, as its row and card mark it beside its title.
    var mark: Mark {
        switch self {
        case .chat(_, let thread):
            switch thread.status {
            case .working: .working
            case .failed: .failed
            case .idle: thread.unread ? .unread : .settled
            }
        case .terminal(_, let terminal):
            terminal.record.status == .needsInput ? .asking : .settled
        }
    }

    /// Where its screen is: the route a row or a card leads to.
    var route: Route {
        switch self {
        case .chat(let host, let thread):
            .chat(host, ChatRef(id: thread.id, made: false))
        case .terminal(let host, let terminal): .terminal(host, terminal.record)
        }
    }

    /// How a session stands, as one mark beside its title says it.
    enum Mark: Hashable, Sendable {
        /// Nothing to say: idle, or a terminal at its prompt.
        case settled
        /// A turn works, or a terminal's program runs.
        case working
        /// A terminal's program waits for the person.
        case asking
        /// A chat's turn ended since a person last looked.
        case unread
        /// A chat's last turn failed.
        case failed
    }
}

extension Session {
    /// What's asked before closing it, as the Mac asks: of a terminal whose program is busy, of
    /// a chat that's working; nil when it closes without asking.
    var askBeforeClosing: Confirmation? {
        switch self {
        case .chat(_, let thread):
            thread.status == .working ? Words.closeWorkingChat(title) : nil
        case .terminal(_, let terminal):
            terminal.record.busy
                ? Words.closeBusyTerminal(terminal.record) : nil
        }
    }
}

extension Session {
    /// What closes it on every device (D13), which stops what runs in it.
    var closeRequest: PhoneRequest {
        switch self {
        case .chat(let host, let thread): .closeThread(host: host, thread: thread.id)
        case .terminal(let host, let terminal):
            .terminal(host: host, terminal: terminal.record.handle, act: .close)
        }
    }
}

extension Session {
    /// How the UI tests find it: `chat-<id>` or `terminal-<handle>`.
    var accessibilityID: String {
        switch self {
        case .chat(_, let thread): "chat-\(thread.id)"
        case .terminal(_, let terminal): "terminal-\(terminal.record.handle)"
        }
    }
}

extension Session {
    /// What closing it is called in a menu.
    var closing: String {
        switch self {
        case .chat: Words.closeChat
        case .terminal: Words.closeTab
        }
    }
}
