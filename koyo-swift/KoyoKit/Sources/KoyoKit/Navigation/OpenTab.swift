import KoyoPhone
import KoyoWire
import SwiftUI

/// A session open on its screen (`SessionScreen`): a terminal's tab or a chat's, which follows it
/// on its host while the screen is on the navigation stack.
@MainActor
enum OpenTab {
    case terminal(TerminalTab)
    case chat(ChatTab)

    /// The tab of the session `route` leads to, which follows it on `phone`.
    init(_ route: Route, phone: Phone) {
        switch route {
        case .terminal(let host, let record):
            self = .terminal(TerminalTab(phone: phone, host: host, record: record))
        case .chat(let host, let chat):
            self = .chat(ChatTab(phone: phone, host: host, thread: chat.id, made: chat.made))
        }
    }

    /// The terminals in its panes.
    var terminals: PaneTerminals {
        switch self {
        case .terminal(let tab): tab.terminals
        case .chat(let tab): tab.terminals
        }
    }

    /// What stops its chat's turn while one works; nil for a terminal, or a chat at rest.
    var stop: (() -> Void)? {
        guard case .chat(let chat) = self, chat.working else { return nil }
        return { Task { await chat.session.stop() } }
    }

    /// Whether it was closed, here or on another device.
    var ended: Bool {
        switch self {
        case .terminal(let tab): tab.session.ended
        case .chat(let tab): tab.ended
        }
    }

    /// Puts its keyboard away, as its screen leaves.
    func putAway() {
        switch self {
        case .terminal(let tab): tab.input.putAway()
        case .chat(let tab): tab.putAway()
        }
    }

    /// Brings a terminal's keyboard back as its screen shows; a chat's composer waits for a touch
    /// while any sibling terminal pane restores its keyboard.
    func bringBack() {
        switch self {
        case .terminal(let tab): tab.input.bringBack()
        case .chat(let tab): tab.bringBack()
        }
    }

    /// Closes it on every device, which stops what runs in it: its screen goes once its host has
    /// it closed.
    func close() async {
        switch self {
        case .terminal(let tab): await tab.session.close()
        case .chat(let tab): await tab.close()
        }
    }

    /// Closes `session` when it is a terminal pane (asking if busy), otherwise hands it to
    /// `fallback` for chat confirmation or direct close.
    func askToClose(_ session: Session, fallback: (Session) -> Void) {
        if case .terminal(let terminal) = self, case .terminal = session {
            Task { await terminal.askToClose() }
        } else if case .chat(let chat) = self, case .terminal = session {
            Task { await chat.terminals.askToClose() }
        } else {
            fallback(session)
        }
    }

    /// Lets it go, as its screen leaves the navigation stack: terminal sessions detach.
    func letGo() {
        switch self {
        case .terminal(let tab): tab.letGo()
        case .chat(let tab): tab.letGo()
        }
    }
}
