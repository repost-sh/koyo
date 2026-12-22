import KoyoPhone
import KoyoWire

/// What the phone shows of each tab, its own and never a Mac's: of a tab, the pane of it shown
/// last on this phone, a swipe, a touch on the strip, a split or an Undo making a pane the one
/// shown; or its info, while it was gone to from that pane and no other was shown since. A pane
/// that leaves its tab leaves with it, and the one shown before it is shown again.
struct ShownPanes: Equatable {
    /// Where the panes of a tab are kept as they're shown: a Mac numbers the panes of a worktree's
    /// tabs apart, and the phone those of each tab it keeps.
    enum Key: Hashable, Sendable {
        case mac(LayoutKey)
        case own(SessionID)
    }

    /// A pane shown, and whether its tab's info was gone to from it.
    private struct Shown: Equatable {
        let pane: TabPane
        var info = false
    }

    /// The panes as they were shown, the latest first, each once.
    private var latest: [Key: [Shown]] = [:]

    /// Shows `pane`, of a tab kept at `key`.
    mutating func show(_ pane: TabPane, of key: Key) {
        latest[key, default: []].removeAll { $0.pane == pane }
        latest[key, default: []].insert(Shown(pane: pane), at: 0)
    }

    /// Shows `page` of `tab`.
    mutating func show(_ page: TabPage, of tab: SessionTab) {
        leaveInfo(of: tab)
        switch page {
        case .pane(let pane): show(pane, of: tab.key)
        case .info:
            show(pane(of: tab), of: tab.key)
            latest[tab.key]?[0].info = true
        }
    }

    /// Puts the info of `tab` away, so a pane of it shows next.
    mutating func leaveInfo(of tab: SessionTab) {
        guard let at = latest[tab.key]?.firstIndex(where: { $0.info && tab.info($0.pane) != nil })
        else { return }
        latest[tab.key]?[at].info = false
    }

    /// The panes shown of `tab`, the latest first.
    func panes(of tab: SessionTab) -> [TabPane] {
        shown(of: tab).map(\.pane)
    }

    /// The pane shown of `tab`, or the one its info was gone to from: the one shown last, else the
    /// one the tab was found by.
    func pane(of tab: SessionTab) -> TabPane {
        shown(of: tab).first?.pane ?? tab.opened
    }

    /// The page shown of `tab`.
    func page(of tab: SessionTab) -> TabPage {
        guard let last = shown(of: tab).first else { return .pane(tab.opened) }
        return last.info ? .info : .pane(last.pane)
    }

    private func shown(of tab: SessionTab) -> [Shown] {
        (latest[tab.key] ?? []).filter { tab.info($0.pane) != nil }
    }
}
