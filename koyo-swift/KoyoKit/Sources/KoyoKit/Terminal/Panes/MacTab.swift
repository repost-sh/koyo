import KoyoPhone
import KoyoWire
import SwiftUI

/// A tab of a Mac's layout as the phone moves through it, found by a session it shows, or as it
/// is once the pane of that session left it: the Mac its pane operations are asked of, the
/// worktree whose layout it is, its place among that worktree's tabs and how many there are, its
/// pane tree to scale, its panes in the tree's order, left to right and top to bottom, with what
/// each holds, and the pane it was found by, or the one shown in place of the pane that left.
/// Which of them the phone shows is the phone's own (`ShownPanes`): the pane the person at the
/// Mac is in plays no part.
struct MacTab: Hashable, Sendable {
    let mac: DeviceKey
    let key: LayoutKey
    let place: Int
    let count: Int
    let layout: PaneLayout<UInt64>
    let panes: [PaneInfo]
    let opened: UInt64

    /// The tab of `layout`, the layout of the worktree `key` names, that shows `session`; nil
    /// when none of its tabs does, as for a session of another host.
    init?(showing session: SessionID, in layout: MacLayout, key: LayoutKey) {
        guard session.host == key.host,
            let place = layout.tabs.firstIndex(where: { tab in
                tab.panes.contains { $0.shows(session) }
            }),
            let opened = layout.tabs[place].panes.first(where: { $0.shows(session) })
        else { return nil }
        self.init(place: place, of: layout, key: key, opened: opened.pane)
    }

    /// The tab `last` is in `layout` once the pane it was found by left it, closed or moved away,
    /// here or on the Mac: the tab holding the rest of its panes, found by the pane shown in the
    /// one's place, the one after it, else the one before; nil once none of the rest is in a tab,
    /// as once the tab is closed.
    init?(following last: MacTab, in layout: MacLayout) {
        let rest = Set(last.panes.map(\.pane)).subtracting([last.opened])
        guard
            let place = layout.tabs.firstIndex(where: { tab in
                tab.panes.contains { rest.contains($0.pane) }
            })
        else { return nil }
        let left = layout.tabs[place].panes.map(\.pane)
        let next = last.layout.shownAfterClosing(last.opened).flatMap {
            left.contains($0) ? $0 : nil
        }
        guard let opened = next ?? left.first(where: rest.contains) else { return nil }
        self.init(place: place, of: layout, key: last.key, opened: opened)
    }

    private init(place: Int, of layout: MacLayout, key: LayoutKey, opened: UInt64) {
        let tab = layout.tabs[place]
        let tree = PaneLayout(tab.layout)
        mac = layout.mac
        self.key = key
        self.place = place
        count = layout.tabs.count
        self.layout = tree
        panes = tree.panes.compactMap { pane in tab.panes.first { $0.pane == pane } }
        self.opened = opened
    }

    /// Whether `session` belongs to a multi-pane tab of `worktree` in `phone`'s layout, without
    /// building a `MacTab` or `PaneLayout` tree.
    @MainActor
    static func isStacked(_ session: SessionID, in worktree: Worktree, of phone: Phone) -> Bool {
        guard session.host == worktree.host else { return false }
        let key = LayoutKey(host: worktree.host, worktree: worktree.id)
        guard let layout = phone.layouts[key] else { return false }
        return layout.tabs.contains { tab in
            tab.panes.count > 1 && tab.panes.contains { $0.shows(session) }
        }
    }

    /// The tab that shows `session`, open in `worktree`, in the layout `phone` follows of it; nil
    /// while it has none, when the worktree's sessions stand alone, and when no tab shows it.
    @MainActor
    static func showing(_ session: SessionID, in worktree: Worktree, of phone: Phone) -> MacTab? {
        let key = LayoutKey(host: worktree.host, worktree: worktree.id)
        return phone.layouts[key].flatMap { MacTab(showing: session, in: $0, key: key) }
    }

    /// The tab `last` is in now, in the layout `phone` follows of its worktree, once the pane it
    /// was found by left it; nil once the tab is closed.
    @MainActor
    static func following(_ last: MacTab, of phone: Phone) -> MacTab? {
        phone.layouts[last.key].flatMap { MacTab(following: last, in: $0) }
    }

    /// The pane `pane` names, with what it holds; nil when the tab has none of that id.
    func info(_ pane: UInt64) -> PaneInfo? {
        panes.first { $0.pane == pane }
    }
}

extension PaneInfo {
    /// Whether it shows `session`: a terminal by its handle, a chat by its thread's id, on the
    /// host whose layout it is.
    func shows(_ session: SessionID) -> Bool {
        switch session {
        case .terminal(let key): terminal == key.terminal
        case .chat(let key): chat == key.thread
        }
    }

    /// The live session this pane displays on `host`, if `phone` currently lists it.
    @MainActor
    func session(on host: DeviceKey, of phone: Phone) -> Session? {
        if let handle = terminal,
            let listed = phone.terminalLists[host]?.first(where: { $0.record.handle == handle })
        {
            return .terminal(host: host, listed)
        }
        if let thread = chat,
            let listed = phone.threads[host]?.first(where: { $0.id == thread })
        {
            return .chat(host: host, listed)
        }
        return nil
    }

    /// The AI provider mark for this pane on `host` (for native chats and CLI-hosted chats).
    @MainActor
    func provider(on host: DeviceKey, of phone: Phone) -> Provider? {
        guard case .chat(let provider) = session(on: host, of: phone)?.badge else { return nil }
        return provider
    }
}

extension PaneLayout where Pane == UInt64 {
    /// A Mac's pane tree, each split's first side taking its ratio of the room and the second the
    /// rest, side by side for a row and one above the other for a column.
    init(_ tree: PaneTree) {
        switch tree {
        case .pane(let pane):
            self = .pane(pane)
        case .split(let axis, let ratio, let first, let second):
            self = .split(
                axis == .row ? .horizontal : .vertical,
                [
                    Part(share: ratio, layout: PaneLayout(first)),
                    Part(share: 1 - ratio, layout: PaneLayout(second)),
                ]
            )
        }
    }
}
