import KoyoPhone
import KoyoWire
import SwiftUI

/// A tab of a Mac's layout as the phone moves through it, found by a session it shows, or as it
/// is once the pane of that session left it: the Mac its pane operations are asked of, the
/// worktree whose layout it is, its place among that worktree's tabs and how many there are, its
/// pages to scale in the Mac's tree, in the tree's order, left to right and top to bottom, with
/// what each holds as the core laid it out (`LayoutTab.pages`), and the page it was found
/// by, or the one shown in place of the pane that left. Which of them the phone shows is the
/// phone's own (`ShownPanes`): the pane the person at the Mac is in plays no part.
struct MacTab: Hashable, Sendable {
    let mac: DeviceKey
    let key: LayoutKey
    let place: Int
    let count: Int
    let layout: PaneLayout<TabPane>
    let infos: [TabPane: PaneInfo]
    private(set) var opened: TabPane

    /// The tab of `layout`, the layout of the worktree `key` names, that shows `session`, found by
    /// the pane that shows it; nil when none of its tabs does, as for a session of another host.
    init?(showing session: SessionID, in layout: MacLayout, key: LayoutKey) {
        guard session.host == key.host else { return nil }
        for (place, tab) in layout.tabs.enumerated() {
            if let opened = tab.pages.first(where: { $0.shows(session) }) {
                self.init(
                    tab.layout,
                    pages: tab.pages,
                    at: (place, of: layout.tabs.count),
                    on: layout.mac,
                    key: key,
                    opened: opened.page
                )
                return
            }
        }
        return nil
    }

    /// The tab `last` is in `layout` once the pane it was found by left it, closed or moved away,
    /// here or on the Mac: the tab holding the rest of its panes, found by the pane shown in the
    /// one's place, the one after it, else the one before; nil once none of the rest is in a tab,
    /// as once the tab is closed.
    init?(following last: MacTab, in layout: MacLayout) {
        let rest = Set(last.layout.panes).subtracting([last.opened])
        guard
            let place = layout.tabs.firstIndex(where: { tab in
                tab.pages.contains { rest.contains($0.page) }
            })
        else { return nil }
        let tab = layout.tabs[place]
        let left = PaneLayout(tab.layout, pages: tab.pages).panes
        let next = last.layout.shownAfterClosing(last.opened).flatMap {
            left.contains($0) ? $0 : nil
        }
        guard let opened = next ?? left.first(where: rest.contains) else { return nil }
        self.init(
            tab.layout,
            pages: tab.pages,
            at: (place, of: layout.tabs.count),
            on: layout.mac,
            key: last.key,
            opened: opened
        )
    }

    /// The tab `row` of the home's card of the worktree `key` names holds, a tab of the Mac's
    /// layout of it, as the row leads to it: found by its place, on its first page, until it's
    /// opened on the one the Mac shows (`opened(on:)`). Nil for a tab of no page.
    init?(_ row: HomeTab, key: LayoutKey) {
        guard let opened = row.tab.pages.first?.page else { return nil }
        self.init(
            row.tab.layout,
            pages: row.tab.pages,
            at: (row.place, of: row.tabs),
            on: row.mac,
            key: key,
            opened: opened
        )
    }

    /// The tab of the pane tree `tree` and the pages `pages`, at its place among the `count` tabs
    /// of the layout the Mac `mac` lays out of the worktree `key` names, found by the page
    /// `opened`.
    private init(
        _ tree: PaneTree,
        pages: [PaneInfo],
        at place: (Int, of: Int),
        on mac: DeviceKey,
        key: LayoutKey,
        opened: TabPane
    ) {
        self.mac = mac
        self.key = key
        self.place = place.0
        count = place.of
        layout = PaneLayout(tree, pages: pages)
        infos = Dictionary(pages.map { ($0.page, $0) }) { first, _ in first }
        self.opened = opened
    }

    /// It found by `page` while that's one of its pages, as a row opens its tab on the page the
    /// Mac shows of it; as it is else.
    func opened(on page: TabPane?) -> MacTab {
        guard let page, infos[page] != nil else { return self }
        var opened = self
        opened.opened = page
        return opened
    }

    /// The page the Mac shows of it, the pane the person at the Mac is in, of a terminal group the
    /// terminal it shows, as the layout of its worktree `phone` holds says; nil while the Mac
    /// shows none of its pages.
    @MainActor
    func shownOnTheMac(of phone: Phone) -> TabPane? {
        let tabs = phone.arrangements[key]?.tabs ?? []
        return tabs.indices.contains(place) ? tabs[place].shownOnTheMac : nil
    }

    /// The pane of its terminal group, if it holds one.
    var group: UInt64? {
        infos.keys.lazy.compactMap { page -> UInt64? in
            guard case .grouped(let group, _) = page else { return nil }
            return group
        }.first
    }

    /// The tab that shows `session`, open in `worktree`, in the layout `phone` follows of it; nil
    /// while it has none, when the worktree's sessions stand alone, and when no tab shows it.
    @MainActor
    static func showing(_ session: SessionID, in worktree: Worktree, of phone: Phone) -> MacTab? {
        let key = LayoutKey(host: worktree.host, worktree: worktree.id)
        return phone.arrangements[key].flatMap {
            MacTab(showing: session, in: $0, key: key)
        }
    }

    /// The terminals of its panes, or of its pane `alone`, whose programs closing it ends, as the
    /// Mac asks about them before it closes one (`terminals/stop.rs`), each as `listed` has it, by its handle: one of
    /// a terminal group until its program exited, as closing the group ends them all at once; one
    /// of its own while its program is busy. A terminal `listed` hasn't is left out.
    func ending(
        in alone: UInt64? = nil,
        _ listed: (String) -> TerminalSummary?
    ) -> [TerminalSummary] {
        layout.panes.compactMap { page in
            guard alone == nil || page.pane == alone, let info = infos[page],
                info.kind == .terminal,
                let terminal = info.terminal.flatMap(listed)
            else { return nil }
            switch page {
            case .grouped: return terminal.record.running ? terminal : nil
            case .pane: return terminal.record.busy ? terminal : nil
            }
        }
    }

    /// The tab `last` is in now, in the layout `phone` follows of its worktree, once the pane it
    /// was found by left it; nil once the tab is closed.
    @MainActor
    static func following(_ last: MacTab, of phone: Phone) -> MacTab? {
        phone.arrangements[last.key].flatMap { MacTab(following: last, in: $0) }
    }
}

extension PaneInfo {
    /// The page it is, as the phone moves through its tab.
    var page: TabPane {
        guard group != nil, let terminal else { return .pane(pane) }
        return .grouped(pane, terminal: terminal)
    }

    /// Whether it shows `session`, on the host whose layout it is (`shown`).
    func shows(_ session: SessionID) -> Bool {
        shown(on: session.host).contains(session)
    }

    /// The sessions it shows on `host`, the host whose layout it is: its terminal by its handle,
    /// its chat by its thread's id.
    func shown(on host: DeviceKey) -> [SessionID] {
        [
            terminal.map { .terminal(TerminalKey(host: host, terminal: $0)) },
            chat.map { .chat(ChatKey(host: host, thread: $0)) },
        ].compactMap(\.self)
    }

    /// The AI provider mark for this pane on `host` (for native chats and CLI-hosted chats).
    @MainActor
    func provider(on host: DeviceKey, of phone: Phone) -> Provider? {
        guard let session = session(on: host),
            case .chat(let provider) = Session.open(session, on: phone)?.badge
        else { return nil }
        return provider
    }
}

extension LayoutTab {
    /// The page of it the Mac shows, the one the person at the Mac is in; nil while that's none of
    /// its pages.
    var shownOnTheMac: TabPane? {
        current.flatMap { pages.indices.contains($0) ? pages[$0].page : nil }
    }
}

extension PaneLayout where Pane == TabPane {
    /// The panes of a Mac's tab of the pane tree `tree`, its pages `pages` (`LayoutTab.pages`), as
    /// the phone moves through them, laid out to scale as the Mac lays them out: each split's
    /// first side taking its ratio of the room and the second the rest, side by side for a row and
    /// one above the other for a column; a terminal group's terminals side by side in its room,
    /// each an even share, in the group's order.
    init(_ tree: PaneTree, pages: [PaneInfo]) {
        self.init(tree, of: pages.map(\.page))
    }

    private init(_ tree: PaneTree, of pages: [TabPane]) {
        switch tree {
        case .pane(let pane):
            let held = pages.filter { $0.pane == pane }
            if let only = held.first, held.count == 1 {
                self = .pane(only)
            } else {
                self = .split(.horizontal, held.map { Part(share: 1, layout: .pane($0)) })
            }
        case .split(let axis, let ratio, let first, let second):
            self = .split(
                axis == .row ? .horizontal : .vertical,
                [
                    Part(share: ratio, layout: PaneLayout(first, of: pages)),
                    Part(share: 1 - ratio, layout: PaneLayout(second, of: pages)),
                ]
            )
        }
    }
}
