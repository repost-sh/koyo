import Foundation
import Testing

@testable import KoyoWire

/// What the core says of a Mac's layout, settings, look and spaces, as `phone_host fixtures` captured it
/// from a Mac's app through its gateway, reads.
struct LayoutWireTests {
    private func update(_ name: String) throws -> Update {
        try Fixtures.decode(Update.self, name)
    }

    private func answer(_ name: String) throws -> Answer {
        try Fixtures.decode(Outcome.self, name).result.get()
    }

    @Test func aWorktreesLayoutReadsItsTabsTreesAndPanes() throws {
        guard case .layout(let host, let worktree, let followed) = try update("update-layout.json"),
            let layout = followed
        else {
            Issue.record("the layout didn't read as one")
            return
        }
        #expect(layout.mac == host && !worktree.isEmpty)
        #expect(layout.tabs.map(\.index) == [0, 1])
        let first = try #require(layout.tabs.first)
        #expect(first.selected && first.current == 1)
        #expect(first.layout == .split(axis: .row, ratio: 0.6, first: .pane(1), second: .pane(2)))
        #expect(first.panes.map(\.kind) == [.terminal, .chat])
        #expect(first.panes.map(\.terminal) == ["term_1", nil])
        #expect(first.panes.map(\.chat) == [nil, "thread-1"])
        #expect(layout.tabs.last?.layout == .pane(3))
    }

    @Test func aSplitClosedAndNoLayoutRead() throws {
        guard case .pane(let placed) = try answer("answer-pane.json"),
            case .closed(let closed) = try answer("answer-pane-closed.json"),
            case .layout(_, _, let split?) = try update("update-layout-split.json"),
            case .layout(_, _, let none) = try update("update-layout-none.json")
        else {
            Issue.record("a split, a close or a layout read as another")
            return
        }
        let shown = try #require(split.tabs.first)
        #expect(shown.panes.map(\.pane).contains(placed.pane) && placed.tab == 0)
        guard
            case .split(
                axis: .row,
                ratio: _,
                first: .split(axis: .row, ratio: 0.5, first: _, second: _),
                second: _
            ) = shown.layout
        else {
            Issue.record("the split pane isn't beside the one split: \(shown.layout)")
            return
        }
        #expect(closed.reopen != nil)
        #expect(none == nil)
    }

    @Test func aMacsBranchPrefixAndLookRead() throws {
        guard case .settings(_, let prefix, let themes?) = try update("update-settings.json"),
            case .look(_, let look?) = try update("update-look.json")
        else {
            Issue.record("the settings or the look read as another")
            return
        }
        #expect(prefix == .custom("me"))
        #expect(themes == PickedThemes(dark: "", light: ""), "the Mac's own, none of Koyo's")
        let ground = RGB(red: 0x1C, green: 0x1A, blue: 0x2B)
        #expect(look.dark.colors.background == ground)
        #expect(look.dark.colors.palette.count == 16)
        #expect(look.dark.ui.canvas == ground)
        #expect(look.dark.ui.accent == RGB(red: 0xB4, green: 0xBE, blue: 0xFE))
        #expect(look.light.colors.background == RGB(red: 0xF6, green: 0xF2, blue: 0xFF))
    }

    @Test func aMacsSpacesReadTheirProjectsAndWorktreesInOrder() throws {
        guard case .sidebar(_, let followed?) = try update("update-sidebar.json") else {
            Issue.record("the spaces read as another")
            return
        }
        #expect(followed.spaces.map(\.name) == ["Work", "Side"])
        #expect(followed.shown == 1)
        let placed = try #require(followed.spaces.first?.projects.first)
        #expect(placed.worktrees.count == 1)
        #expect(followed.spaces.last?.projects.isEmpty == true)
    }

    @Test func theThemesAMacCanBeSetToReadDarkFirst() throws {
        guard case .themes(let themes) = try answer("answer-themes.json") else {
            Issue.record("the themes read as another answer")
            return
        }
        #expect(themes.filter(\.dark).count == 82)
        #expect(themes.filter { !$0.dark }.count == 37)
        #expect(themes.first { $0.id == "ayu-mirage" }?.variant == "Mirage")
        let darkFirst = themes.prefix(82).allSatisfy(\.dark)
        #expect(darkFirst)
    }
}
