import KoyoPhone

/// The tabs the phone keeps itself of sessions no tab of a Mac's layout shows, as on a host no
/// Mac's app lays out: a session opened beside another shares its tab, right after it, as a pane
/// split off it does on a Mac. They're this phone's alone, for as long as it runs; a Mac's layout
/// of the same sessions takes their place.
struct OwnTabs {
    /// A session in a pane of its tab, numbered as it joined it.
    struct Pane: Hashable, Sendable {
        let id: UInt64
        let session: SessionID
    }

    struct Tab: Hashable, Sendable {
        /// The session the others were opened beside, which the tab is known by.
        let first: SessionID
        /// Its panes, left to right.
        fileprivate(set) var panes: [Pane]

        /// `session` alone.
        init(_ session: SessionID) {
            first = session
            panes = [Pane(id: 0, session: session)]
        }
    }

    private var tabs: [Tab] = []

    /// The tab of `session`: the one it shares, else one of its own.
    func tab(of session: SessionID) -> Tab {
        at(session).map { tabs[$0] } ?? Tab(session)
    }

    /// Puts `new` right after `session` in its tab: the pane it's in.
    mutating func add(_ new: SessionID, beside session: SessionID) -> UInt64 {
        var tab = tab(of: session)
        let id = (tab.panes.map(\.id).max() ?? 0) + 1
        let after = tab.panes.firstIndex { $0.session == session } ?? tab.panes.endIndex - 1
        tab.panes.insert(Pane(id: id, session: new), at: after + 1)
        if let held = at(session) { tabs[held] = tab } else { tabs.append(tab) }
        return id
    }

    private func at(_ session: SessionID) -> Int? {
        tabs.firstIndex { $0.panes.contains { $0.session == session } }
    }
}
