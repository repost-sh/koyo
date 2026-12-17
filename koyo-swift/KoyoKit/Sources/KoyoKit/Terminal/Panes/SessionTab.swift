import KoyoPhone
import KoyoWire
import SwiftUI

/// What a session's page moves through: the panes of the tab of a Mac's layout that shows it; or,
/// for a session no Mac lays out, those of the tab the phone keeps of it (`OwnTabs`), itself alone
/// until another is opened beside it. Its info comes after them either way (`TabPage`).
struct SessionTab: Hashable, Sendable {
    let host: DeviceKey
    /// The tab of a Mac's layout whose panes these are; nil for one the phone keeps.
    let mac: MacTab?
    /// What's shown of it is kept by.
    let key: ShownPanes.Key
    let layout: PaneLayout<UInt64>
    let panes: [PaneInfo]
    /// The pane it was found by.
    let opened: UInt64

    init(_ tab: MacTab) {
        host = tab.key.host
        mac = tab
        key = .mac(tab.key)
        layout = tab.layout
        panes = tab.panes
        opened = tab.opened
    }

    /// The tab `own` as the phone keeps it, found by `session`: its panes side by side, each of a
    /// session still open on `phone`.
    @MainActor
    init(_ own: OwnTabs.Tab, showing session: SessionID, on phone: Phone) {
        let held = own.panes.filter {
            $0.session == session || Session.open($0.session, on: phone) != nil
        }
        host = session.host
        mac = nil
        key = .own(own.first)
        layout =
            held.count == 1
            ? .pane(held[0].id)
            : .split(.horizontal, held.map { .init(share: 1, layout: .pane($0.id)) })
        panes = held.map { PaneInfo(pane: $0.id, showing: $0.session) }
        opened = held.first { $0.session == session }?.id ?? held[0].id
    }

    /// The pane `pane` names, with what it holds; nil when the tab has none of that id.
    func info(_ pane: UInt64) -> PaneInfo? {
        panes.first { $0.pane == pane }
    }

    /// The pane `page` is; nil for the info.
    func info(_ page: TabPage) -> PaneInfo? {
        if case .pane(let pane) = page { info(pane) } else { nil }
    }

    /// The session in the pane `pane`; nil for a pane of none.
    func session(_ pane: UInt64) -> SessionID? {
        info(pane)?.session(on: host)
    }

    /// The chat its info is about, as the Mac's details sidebar picks one: of the chats in it, the
    /// one shown last of `latest`, the panes shown, the latest first; else the first. A chat in its
    /// provider's own CLI is its terminal's, so it has none.
    func detailed(latest: [UInt64]) -> ChatKey? {
        let chats = (latest + panes.map(\.pane)).lazy.compactMap { pane -> ChatKey? in
            if case .chat(let key) = session(pane) { key } else { nil }
        }
        return chats.first
    }
}

extension PaneInfo {
    /// A pane of the phone's own that shows `session`.
    fileprivate init(pane: UInt64, showing session: SessionID) {
        switch session {
        case .terminal(let key):
            self.init(pane: pane, kind: .terminal, terminal: key.terminal, chat: nil)
        case .chat(let key):
            self.init(pane: pane, kind: .chat, terminal: nil, chat: key.thread)
        }
    }

    /// The session it shows on `host`, a chat in its provider's own CLI as its terminal; nil for a
    /// pane of none.
    func session(on host: DeviceKey) -> SessionID? {
        if let terminal { return .terminal(TerminalKey(host: host, terminal: terminal)) }
        return chat.map { .chat(ChatKey(host: host, thread: $0)) }
    }
}

extension Session {
    /// The session `id` names while it's open on its host, as `phone` lists it.
    @MainActor
    static func open(_ id: SessionID, on phone: Phone) -> Session? {
        switch id {
        case .terminal(let key):
            phone.terminalLists[key.host]?
                .first { $0.record.handle == key.terminal }
                .map { .terminal(host: key.host, $0) }
        case .chat(let key):
            phone.threads[key.host]?
                .first { $0.id == key.thread && $0.tabOpen }
                .map { .chat(host: key.host, $0) }
        }
    }
}
