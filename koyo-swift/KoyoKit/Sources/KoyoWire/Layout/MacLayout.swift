import Foundation

/// A worktree's tabs as a Mac's app lays them out (`koyo_phone::Layout`): the Mac, which its
/// pane operations are asked of, and the tabs in order.
package struct MacLayout: Decodable, Hashable, Sendable {
    package let mac: DeviceKey
    package let tabs: [LayoutTab]
}

extension MacLayout {
    /// What its tabs' panes show, each once, tab by tab and each tab's panes in order: a
    /// terminal by its handle, else a chat by its thread's id.
    package var shows: [PaneWith] {
        var seen = Set<PaneWith>()
        let shown = tabs.flatMap(\.panes).compactMap { pane in
            pane.terminal.map(PaneWith.terminal) ?? pane.chat.map(PaneWith.chat)
        }
        return shown.filter { seen.insert($0).inserted }
    }
}

/// One tab of a Mac's layout: its place, whether its worktree shows it on the Mac, its pane
/// tree, its panes in layout order, and the pane the person at the Mac is in, which the phone
/// doesn't follow.
package struct LayoutTab: Decodable, Hashable, Sendable {
    package let index: Int
    package let selected: Bool
    package let layout: PaneTree
    package let panes: [PaneInfo]
    package let current: UInt64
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

/// One pane of a tab: its id, what it shows, its title, and what it holds, a page by its
/// address, a viewer by its file, a terminal by its handle, a chat by its thread's id once it has
/// one (a chat in its provider's own CLI has its terminal too).
package struct PaneInfo: Decodable, Hashable, Sendable {
    package let pane: UInt64
    package let kind: PaneKind
    package let title: String
    package let url: String?
    package let file: String?
    package let terminal: String?
    package let chat: String?
    /// Whether it's the pane the person at the Mac is in.
    package let focused: Bool

    /// A pane no Mac lays out, which shows the terminal or the chat named.
    package init(pane: UInt64, kind: PaneKind, terminal: String?, chat: String?) {
        self.pane = pane
        self.kind = kind
        title = ""
        self.terminal = terminal
        self.chat = chat
        url = nil
        file = nil
        focused = false
    }
}

/// What a pane shows.
package enum PaneKind: String, Decodable, Hashable, Sendable {
    case terminal, browser, editor, viewer, chat, desktop, device, launcher
}
