import KoyoPhone
import KoyoWire
import SwiftUI

extension TabSpace {
    /// Where the space opens.
    enum Entry: Hashable {
        /// A terminal's page, up close.
        case terminal(DeviceKey, TerminalRecord)
        /// A chat's page, up close.
        case chat(DeviceKey, ChatRef)
        /// The overview, ringed on the last tab used.
        case overview
    }
}

/// The tab the zoom space stands on (`TabSpace`): a terminal's or a chat's, whose page its card
/// draws live.
@MainActor
enum SpaceTab {
    case terminal(TerminalTab)
    case chat(ChatTab)

    /// The session the space opens up close at `entry`, and its tab; nil for the overview.
    static func taken(
        at entry: TabSpace.Entry,
        phone: Phone
    ) -> (focus: SessionID, tab: SpaceTab)? {
        switch entry {
        case .terminal(let host, let record):
            (
                .terminal(TerminalKey(host: host, terminal: record.handle)),
                .terminal(TerminalTab(phone: phone, host: host, record: record))
            )
        case .chat(let host, let chat):
            (
                .chat(ChatKey(host: host, thread: chat.id)),
                .chat(ChatTab(phone: phone, host: host, thread: chat.id, made: chat.made))
            )
        case .overview: nil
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

    /// Whether its page scrolls under the space's header, a chat's does, so the header's soft
    /// edge goes over its words as it did over a chat's screen's.
    var scrollsUnderHeader: Bool {
        if case .chat = self { true } else { false }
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
        case .chat(let tab): tab.keyboard = false
        }
    }

    /// Brings a terminal's keyboard back as the space settles on its page; a chat's composer
    /// waits for a touch.
    func bringBack() {
        if case .terminal(let tab) = self { tab.input.bringBack() }
    }

    /// Lets it go, as another tab is taken or the space closes: a terminal's session detaches,
    /// a chat stops being followed here.
    func letGo() {
        switch self {
        case .terminal(let tab): tab.session.detach()
        case .chat(let tab): tab.leave()
        }
    }
}
