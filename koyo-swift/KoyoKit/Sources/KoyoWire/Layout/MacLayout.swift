import Foundation

/// A worktree's tabs as a Mac's app lays them out (`koyo_phone::Layout`): the Mac, which its
/// pane operations are asked of, and the tabs in order.
package struct MacLayout: Decodable, Hashable, Sendable {
    package let mac: DeviceKey
    package let tabs: [LayoutTab]
}

/// One tab of a Mac's layout: its pane tree; its pages, in layout order, a terminal group's
/// terminals each one in the group's order, any other pane itself; and the page the person at the
/// Mac is in, by its place among them, which the phone doesn't follow, nil while it's none.
package struct LayoutTab: Decodable, Hashable, Sendable {
    package let layout: PaneTree
    package let pages: [PaneInfo]
    package let current: Int?
}

/// How a tab's panes are laid out: a split of two layouts, `first` left of or above `second`,
/// `ratio` the share `first` takes; or one pane, by its id.
package indirect enum PaneTree: Decodable, Hashable, Sendable {
    case split(axis: PaneAxis, ratio: Double, first: PaneTree, second: PaneTree)
    case pane(UInt64)

    private enum CodingKeys: String, CodingKey {
        case axis, ratio, first, second, pane
    }

    package init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        if let pane = try container.decodeIfPresent(UInt64.self, forKey: .pane) {
            self = .pane(pane)
            return
        }
        self = .split(
            axis: try container.decode(PaneAxis.self, forKey: .axis),
            ratio: try container.decode(Double.self, forKey: .ratio),
            first: try container.decode(PaneTree.self, forKey: .first),
            second: try container.decode(PaneTree.self, forKey: .second)
        )
    }
}

/// Which way a split lays its two sides out: side by side, or one above the other.
package enum PaneAxis: String, Decodable, Hashable, Sendable {
    case row, column
}

/// One page of a tab as the core lays it out (`koyo_phone::LaidPage`), a pane of the tab or a
/// terminal of its terminal group: the pane it is, or is in, by its id, what it shows, its title,
/// and what it holds, a page by its address, a viewer by its file, a terminal by its handle, a chat
/// by its thread's id once it has one (a chat in its provider's own CLI has its terminal too).
package struct PaneInfo: Decodable, Hashable, Sendable {
    package let pane: UInt64
    package let kind: PaneKind
    package let title: String
    /// The title of the terminal group its terminal is of; nil for a pane of its own.
    package let group: String?
    package let url: String?
    package let file: String?
    package let terminal: String?
    package let chat: String?
    /// Where its menu offers to move its terminal; nil when it offers no move.
    package let moves: MoveTo?

    /// A pane no Mac lays out, which shows the terminal or the chat named.
    package init(pane: UInt64, kind: PaneKind, terminal: String?, chat: String?) {
        self.pane = pane
        self.kind = kind
        title = ""
        group = nil
        url = nil
        file = nil
        self.terminal = terminal
        self.chat = chat
        moves = nil
    }
}

/// Where a page's menu offers to move its terminal: out of its worktree's terminal group into a tab
/// of its own, or out of a pane of its own back in the group.
package enum MoveTo: String, Decodable, Hashable, Sendable {
    case newTab = "new_tab"
    case group
}

/// What a page shows.
package enum PaneKind: String, Decodable, Hashable, Sendable {
    case terminal, browser, editor, viewer, chat, desktop, device, launcher
}
