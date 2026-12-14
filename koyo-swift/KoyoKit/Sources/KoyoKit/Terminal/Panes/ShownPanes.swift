import KoyoPhone
import KoyoWire

/// The pane the phone shows of each tab of the Macs' layouts, its own and never the Mac's: of a
/// tab, the pane of it shown last on this phone, a swipe, a touch on the strip, a split, an Undo
/// or the session opened making a pane the one shown. A pane that leaves its tab leaves with it,
/// and the one shown before it is shown again.
struct ShownPanes: Equatable {
    /// Each worktree's panes as they were shown, the latest first, each once.
    private var latest: [LayoutKey: [UInt64]] = [:]

    /// Shows `pane`, of a tab of the worktree `key` names.
    mutating func show(_ pane: UInt64, of key: LayoutKey) {
        latest[key, default: []].removeAll { $0 == pane }
        latest[key, default: []].insert(pane, at: 0)
    }

    /// The pane shown of `tab`: the one of its panes shown last, else the pane of the session
    /// it was found by.
    func shown(in tab: MacTab) -> UInt64 {
        let panes = Set(tab.panes.map(\.pane))
        return latest[tab.key]?.first(where: panes.contains) ?? tab.opened
    }
}
