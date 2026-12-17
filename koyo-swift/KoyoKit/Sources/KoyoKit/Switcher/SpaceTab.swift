import KoyoPhone
import KoyoWire
import SwiftUI

/// The tab the zoom space stands on (`TabSpace`): a terminal's or a chat's, whose page its card
/// draws live.
@MainActor
enum SpaceTab {
    case terminal(TerminalTab)
    case chat(ChatTab)

    /// The session `route` leads to, and its tab, which follows it on `phone`.
    static func opening(_ route: Route, phone: Phone) -> (focus: SessionID, tab: SpaceTab) {
        switch route {
        case .terminal(let host, let record):
            (
                route.session,
                .terminal(TerminalTab(phone: phone, host: host, record: record))
            )
        case .chat(let host, let chat):
            (
                route.session,
                .chat(ChatTab(phone: phone, host: host, thread: chat.id, made: chat.made))
            )
        }
    }

    /// The ground its page is drawn on, which shows through as the space zooms: a terminal's
    /// screen's, a chat's own.
    var ground: Color {
        switch self {
        case .terminal(let tab): tab.background.color
        case .chat: Palette.chat
        }
    }

    /// Whether its page reads dark: a terminal's by its ground, a chat's as the system's
    /// appearance, `scheme`, has it.
    func isDark(in scheme: ColorScheme) -> Bool {
        switch self {
        case .terminal(let tab): tab.background.isDark
        case .chat: scheme == .dark
        }
    }

    /// Its chat's tab; nil for a terminal's.
    var chat: ChatTab? {
        if case .chat(let tab) = self { tab } else { nil }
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

    /// Puts its keyboard away, as the space zooms out.
    func putAway() {
        switch self {
        case .terminal(let tab): tab.input.putAway()
        case .chat(let tab): tab.putAway()
        }
    }

    /// Brings a terminal's keyboard back as the space settles on its page; a chat's composer
    /// waits for a touch while any sibling terminal pane restores its keyboard.
    func bringBack() {
        switch self {
        case .terminal(let tab): tab.input.bringBack()
        case .chat(let tab): tab.bringBack()
        }
    }

    /// Closes it on every device, which stops what runs in it: its page goes once its host has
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
        } else if case .chat(let chat) = self, case .terminal = session,
            let terminals = chat.terminals
        {
            Task { await terminals.askToClose() }
        } else {
            fallback(session)
        }
    }

    /// Lets it go, as another tab is taken or the space closes: terminal sessions detach.
    func letGo() {
        switch self {
        case .terminal(let tab): tab.letGo()
        case .chat(let tab): tab.letGo()
        }
    }
}
