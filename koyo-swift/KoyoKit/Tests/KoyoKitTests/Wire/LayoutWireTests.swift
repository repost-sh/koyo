import Foundation
import Testing

@testable import KoyoWire

/// What the core says of a Mac's layout, settings and look, as `phone_host fixtures` captured it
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
        #expect(layout.tabs.count == 2)
        let first = try #require(layout.tabs.first)
        #expect(first.current == 0)
        #expect(first.layout == .split(axis: .row, ratio: 0.6, first: .pane(1), second: .pane(2)))
        #expect(first.pages.map(\.kind) == [.terminal, .chat])
        #expect(first.pages.map(\.terminal) == ["term_1", nil])
        #expect(first.pages.map(\.chat) == [nil, "thread-1"])
        #expect(layout.tabs.last?.layout == .pane(3))
    }

    /// A terminal group reads as the pages of the terminals it holds, in its order, each by its
    /// handle, called as the group is and moving out of it, beside the chat of its tab; no other page
    /// is of a group.
    @Test func aTerminalGroupReadsItsTerminalsAsPagesInOrder() throws {
        guard case .layout(_, _, let layout?) = try update("update-layout-group.json") else {
            Issue.record("the layout didn't read as one")
            return
        }
        let group = layout.tabs.flatMap(\.pages).filter { $0.group != nil }
        #expect(group.map(\.title) == ["zsh", "web", "tests"])
        #expect(group.map(\.terminal) == ["term_zsh", "term_web", "term_tests"])
        #expect(group.allSatisfy { $0.group == "Terminals" && $0.moves == .newTab })
        #expect(layout.tabs.last?.pages.map(\.chat) == ["thread-2", nil, nil, nil])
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
        #expect(shown.pages.map(\.pane).contains(placed.pane) && placed.tab == 0)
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
            case .look(_, let look) = try update("update-look.json")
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

    @Test func aMacsAccountsReadWithTheirUsage() throws {
        guard case .accounts(_, let accounts) = try update("update-accounts.json") else {
            Issue.record("the accounts read as another")
            return
        }
        #expect(accounts.map(\.provider) == [.claude, .claude, .antigravity])
        #expect(accounts.map(\.inUse) == [true, false, true])
        let used = try #require(accounts.first)
        #expect(used.id == "ana@example.com" && used.name == "ana@example.com")
        #expect(used.windows.map(\.name) == ["7 days", "5 hours"])
        #expect(used.windows.map(\.percent) == [62, 81])
        let read = try #require(used.read)
        let week = try #require(used.windows.first)
        #expect(week.used(at: read) == 62)
        let resets = try #require(week.resets(after: read))
        #expect(week.used(at: resets) == 0, "past its reset, none of it")
        #expect(accounts[1].read == nil && accounts[1].windows.isEmpty)
        #expect(accounts[2].plan == "Google AI Pro")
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
