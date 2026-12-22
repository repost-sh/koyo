import SwiftUI

/// A page of a session's tab as the phone moves through it: one of its panes, or its info, which
/// is always there after the last of them.
enum TabPage: Hashable, Sendable {
    case pane(TabPane)
    case info

    /// What the info is marked by, on the strip and on the map.
    static let infoSymbol = "info.circle"

    /// The pane it is; nil for the info.
    var pane: TabPane? {
        if case .pane(let pane) = self { pane } else { nil }
    }
}

/// One of a tab's panes as the phone moves through them, each a page of its own: a pane of the
/// tab, by its id; or a terminal of a terminal group, which the Mac shows one at a time in the
/// group's pane, by that pane and the terminal's handle.
enum TabPane: Hashable, Sendable {
    case pane(UInt64)
    case grouped(UInt64, terminal: String)

    /// The pane of the tab it is, or, for a terminal of a group, the group's: the pane the Mac's
    /// pane operations take.
    var pane: UInt64 {
        switch self {
        case .pane(let pane), .grouped(let pane, _): pane
        }
    }
}

extension PaneLayout where Pane == TabPane {
    /// How much of the map the info takes beside the panes.
    private static var infoShare: Double { 0.22 }

    /// The tab's pages laid out: its panes as the Mac lays them out, and its info a column of its
    /// own at their far right.
    var withInfo: PaneLayout<TabPage> {
        .split(
            .horizontal,
            [
                .init(share: 1 - Self.infoShare, layout: map(TabPage.pane)),
                .init(share: Self.infoShare, layout: .pane(.info)),
            ]
        )
    }
}

extension PaneLayout {
    /// The same layout with each pane as `named` names it.
    func map<Named: Hashable>(_ named: (Pane) -> Named) -> PaneLayout<Named> {
        switch self {
        case .pane(let pane): .pane(named(pane))
        case .split(let axis, let parts):
            .split(axis, parts.map { .init(share: $0.share, layout: $0.layout.map(named)) })
        }
    }
}
