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

extension Session {
    /// The session `id` names while it's open on its host, as the home `phone` holds lists it.
    @MainActor
    static func open(_ id: SessionID, on phone: Phone) -> Session? {
        phone.sessions[id]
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

    /// What it's called: a chat's title; a terminal's, the title its program set, else what it
    /// runs, as the Mac calls it.
    var title: String {
        switch self {
        case .chat(_, let thread): Words.chatTitle(thread.title)
        case .terminal(_, let terminal): terminal.title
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

    /// What goes on in it, as its row, its card and its header say it.
    var activity: Activity {
        switch self {
        case .chat(_, let thread): thread.activity
        case .terminal(_, let terminal): terminal.activity
        }
    }

    /// Where its screen is: the route its row leads to.
    var route: Route {
        switch self {
        case .chat(let host, let thread):
            .chat(host, ChatRef(id: thread.id, made: false))
        case .terminal(let host, let terminal): .terminal(host, terminal.record)
        }
    }
}

extension Session {
    /// What's asked before closing it, as the Mac asks: of a terminal whose program is busy, of
    /// a chat at work or waiting for the person; nil when it closes without asking.
    var askBeforeClosing: Confirmation? {
        switch self {
        case .chat(_, let thread):
            thread.activity.atWork ? Words.closeWorkingChat(title) : nil
        case .terminal(_, let terminal):
            terminal.record.busy
                ? Words.closeBusyTerminal(terminal) : nil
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
    /// What closing it is called in its screen's menu.
    var closing: String {
        switch self {
        case .chat: Words.closeChat
        case .terminal: Words.closeTab
        }
    }

    /// What closing it is called in its row's menu on the home: Close Chat, or Close Terminal.
    var closingItsRow: String {
        switch self {
        case .chat: Words.closeChat
        case .terminal: Words.closeTerminal
        }
    }
}

extension Session {
    /// Has `phone` load it first, a chat, as its row comes into view; nothing for a terminal.
    @MainActor
    func preload(on phone: Phone) {
        guard case .chat(let host, let thread) = self else { return }
        phone.prioritizePreload(ChatKey(host: host, thread: thread.id), updatedAt: thread.updatedAt)
    }
}
