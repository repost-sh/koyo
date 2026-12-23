import CoreGraphics
import Foundation
import Testing

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// A tab of a Mac's layout as the phone moves through it, from the layouts `phone_host fixtures`
/// captured of a Mac's app through its gateway: found by a session it shows, its panes in its
/// tree's order and drawn to scale, and found again once that session's pane left it; and the
/// pane the phone shows of it, the phone's own, never the one the person at the Mac is in.
struct MacTabTests {
    private func followed(_ name: String) throws -> (key: LayoutKey, layout: MacLayout) {
        guard
            case .layout(let host, let worktree, let layout?) = try Fixtures.decode(
                Update.self,
                name
            )
        else {
            throw Unread(name: name)
        }
        return (LayoutKey(host: host, worktree: worktree), layout)
    }

    private struct Unread: Error {
        let name: String
    }

    private func tab(showing session: SessionID, in name: String) throws -> MacTab? {
        let (key, layout) = try followed(name)
        return MacTab(showing: session, in: layout, key: key)
    }

    private func terminal(_ handle: String, in name: String) throws -> SessionID {
        .terminal(TerminalKey(host: try followed(name).key.host, terminal: handle))
    }

    @Test func aTabIsFoundByASessionItShowsWithItsPanesInOrderAndToScale() throws {
        let host = try followed("update-layout.json").key.host
        let chat = try #require(
            try tab(
                showing: .chat(ChatKey(host: host, thread: "thread-1")),
                in: "update-layout.json"
            )
        )
        #expect(chat.place == 0 && chat.count == 2)
        #expect(chat.layout.panes == [.pane(1), .pane(2)] && chat.opened == .pane(2))
        let widths = chat.layout.frames(in: CGRect(x: 0, y: 0, width: 100, height: 50))
            .map(\.frame.width)
        #expect(zip(widths, [60.0, 40.0]).allSatisfy { abs($0 - $1) < 0.001 })
        let alone = try #require(
            try tab(showing: terminal("term_2", in: "update-layout.json"), in: "update-layout.json")
        )
        #expect(alone.place == 1 && alone.layout.panes == [.pane(3)])
        #expect(
            try tab(showing: terminal("term_9", in: "update-layout.json"), in: "update-layout.json")
                == nil
        )
        let split = try #require(
            try tab(
                showing: terminal("term_1", in: "update-layout-split.json"),
                in: "update-layout-split.json"
            )
        )
        let panes = split.layout.panes
        #expect(panes.count == 3 && panes.first == .pane(1) && panes.last == .pane(2))
    }

    @Test func thePaneShownIsTheOneOfTheTabShownLastElseTheSessionsOwn() throws {
        let (key, _) = try followed("update-layout.json")
        let opened = try #require(
            try tab(
                showing: .chat(ChatKey(host: key.host, thread: "thread-1")),
                in: "update-layout.json"
            )
        )
        var shown = ShownPanes()
        let tab = SessionTab(opened)
        #expect(shown.pane(of: tab) == .pane(2), "the Mac's current pane, 1, was shown")
        shown.show(.pane(3), of: .mac(key))
        #expect(shown.pane(of: tab) == .pane(2), "a pane of another tab was shown")
        shown.show(.pane(1), of: .mac(key))
        #expect(shown.pane(of: tab) == .pane(1))
        let split = SessionTab(
            try #require(
                try self.tab(
                    showing: terminal("term_1", in: "update-layout-split.json"),
                    in: "update-layout-split.json"
                )
            )
        )
        let new = try #require(split.panes.dropFirst().first)
        shown.show(new, of: .mac(key))
        #expect(shown.pane(of: split) == new)
        #expect(shown.pane(of: tab) == .pane(1), "a pane gone from the tab is still shown")
    }

    /// The info shows in the place of the pane it was gone to from, until another pane is shown.
    @Test func theInfoShowsUntilAnotherPaneIs() throws {
        let (key, _) = try followed("update-layout.json")
        let chat = SessionID.chat(ChatKey(host: key.host, thread: "thread-1"))
        let tab = SessionTab(try #require(try tab(showing: chat, in: "update-layout.json")))
        var shown = ShownPanes()
        shown.show(.info, of: tab)
        #expect(shown.page(of: tab) == .info && shown.pane(of: tab) == .pane(2))
        shown.show(.pane(1), of: tab.key)
        #expect(shown.page(of: tab) == .pane(.pane(1)))
        shown.show(.info, of: tab)
        shown.leaveInfo(of: tab)
        #expect(shown.page(of: tab) == .pane(.pane(1)))
    }

    @Test func aTabIsFollowedOnceThePaneItWasFoundByLeftIt() throws {
        let (key, split) = try followed("update-layout-split.json")
        let (_, closed) = try followed("update-layout.json")
        let new = try #require(split.tabs.first?.pages.first { ![1, 2].contains($0.pane) })
        let handle = try #require(new.terminal)
        let left = try #require(
            MacTab(
                showing: .terminal(TerminalKey(host: key.host, terminal: handle)),
                in: split,
                key: key
            )
        )
        let following = try #require(MacTab(following: left, in: closed))
        #expect(following.layout.panes == [.pane(1), .pane(2)])
        #expect(
            following.opened == .pane(2),
            "the pane after the one that left isn't shown in its place"
        )
    }

    /// A terminal group pages as its terminals, each a pane of its own, in the group's order and
    /// in the group's place in the tab, the info after them; a session of one of its terminals
    /// opens on that terminal's page, whichever the group shows on the Mac.
    @Test func aTerminalGroupPagesAsItsTerminalsInItsPlace() throws {
        let name = "update-layout-group.json"
        let (key, layout) = try followed(name)
        let review = SessionID.chat(ChatKey(host: key.host, thread: "thread-2"))
        let tab = try #require(MacTab(showing: review, in: layout, key: key))
        let laid = layout.tabs[tab.place].pages
        let chat = try #require(laid.first { $0.chat == "thread-2" })
        let group = try #require(laid.first { $0.group != nil })
        let grouped = ["term_zsh", "term_web", "term_tests"].map {
            TabPane.grouped(group.pane, terminal: $0)
        }
        let pages = ([.pane(chat.pane)] + grouped).map(TabPage.pane) + [.info]
        #expect(tab.layout.withInfo.panes == pages)
        #expect(grouped.map { tab.infos[$0]?.title } == ["zsh", "web", "tests"])
        #expect(grouped.map { tab.infos[$0]?.terminal } == ["term_zsh", "term_web", "term_tests"])
        let tests = try #require(try self.tab(showing: terminal("term_tests", in: name), in: name))
        #expect(tests.place == tab.place && tests.opened == grouped[2])
    }

    /// The info is about the chat the person was in last, as the Mac's details are, and about the
    /// first of the tab's before they've been in any; a tab of terminals has none.
    @Test func theInfoIsAboutTheChatShownLast() throws {
        let (layout, _) = try followed("update-layout.json")
        let chat = ChatKey(host: layout.host, thread: "thread-1")
        let tab = SessionTab(
            try #require(try tab(showing: .chat(chat), in: "update-layout.json"))
        )
        #expect(tab.detailed(latest: []) == chat)
        #expect(
            tab.detailed(latest: [.pane(1), .pane(2)]) == chat,
            "a terminal was taken for a chat"
        )
    }

    private func samplePanes() throws -> (terminal: PaneInfo, chat: PaneInfo) {
        let panes = try #require(try followed("update-layout.json").layout.tabs.first?.pages)
        return (
            try #require(panes.first { $0.terminal != nil }),
            try #require(panes.first { $0.chat != nil })
        )
    }

    @MainActor
    @Test func sharedPaneBarInterpolatesOffsetsAcrossTerminalAndChatPanes() throws {
        let (terminalPane, chatPane) = try samplePanes()
        let insetBottom: CGFloat = 34
        let composer = ComposerRoom(height: 120)
        let termClosed = SharedPaneBar.bottomOffset(
            for: terminalPane,
            insetBottom: insetBottom,
            keyboardUp: false,
            composer: nil
        )
        let termOpen = SharedPaneBar.bottomOffset(
            for: terminalPane,
            insetBottom: insetBottom,
            keyboardUp: true,
            composer: nil
        )
        let chatOffset = SharedPaneBar.bottomOffset(
            for: chatPane,
            insetBottom: insetBottom,
            keyboardUp: true,
            composer: composer
        )
        #expect(termClosed == insetBottom + Metrics.Page.plusBottom)
        #expect(termOpen == insetBottom + Metrics.Keys.barHeight + 6)
        #expect(chatOffset == insetBottom + 120 + 6)
        let offsets = [termClosed, chatOffset]
        #expect(PaneScroll.interpolate(offsets, at: 0) == termClosed)
        #expect(PaneScroll.interpolate(offsets, at: 0.5) == (termClosed + chatOffset) / 2)
        #expect(PaneScroll.interpolate(offsets, at: 1) == chatOffset)
        #expect(PaneScroll.interpolate(offsets, at: -0.4) == termClosed)
        #expect(PaneScroll.interpolate(offsets, at: 2.3) == chatOffset)
        #expect(PaneScroll.interpolate([], at: 0.5) == 0)
    }

    @MainActor
    @Test func sharedKeyBarStaysFixedBetweenTerminalsAndSlidesAcrossOtherPanes() throws {
        let (terminalPane, chatPane) = try samplePanes()
        let insetBottom: CGFloat = 336
        #expect(
            SharedKeyBar.bottomOffset(
                for: terminalPane,
                insetBottom: insetBottom,
                keyboardUp: false
            ) == nil
        )
        #expect(
            SharedKeyBar.bottomOffset(
                for: terminalPane,
                insetBottom: insetBottom,
                keyboardUp: true
            ) == insetBottom
        )
        #expect(
            SharedKeyBar.bottomOffset(
                for: chatPane,
                insetBottom: insetBottom,
                keyboardUp: true
            ) == nil
        )

        let width: CGFloat = 400
        let twoTerminals: [CGFloat?] = [insetBottom, insetBottom]
        for page: CGFloat in [-0.3, 0, 0.5, 1, 1.4] {
            #expect(
                PaneScroll.toolbarPlacement(twoTerminals, at: page, width: width)
                    == ToolbarPlacement(x: 0, bottom: insetBottom)
            )
        }

        let termThenChat: [CGFloat?] = [insetBottom, nil]
        #expect(
            PaneScroll.toolbarPlacement(termThenChat, at: 0, width: width)
                == ToolbarPlacement(x: 0, bottom: insetBottom)
        )
        #expect(
            PaneScroll.toolbarPlacement(termThenChat, at: 0.5, width: width)
                == ToolbarPlacement(x: -200, bottom: insetBottom)
        )
        #expect(PaneScroll.toolbarPlacement(termThenChat, at: 1, width: width) == nil)

        let chatThenTerm: [CGFloat?] = [nil, insetBottom]
        #expect(PaneScroll.toolbarPlacement(chatThenTerm, at: 0, width: width) == nil)
        #expect(
            PaneScroll.toolbarPlacement(chatThenTerm, at: 0.25, width: width)
                == ToolbarPlacement(x: 300, bottom: insetBottom)
        )
        #expect(
            PaneScroll.toolbarPlacement(chatThenTerm, at: 1, width: width)
                == ToolbarPlacement(x: 0, bottom: insetBottom)
        )

        #expect(PaneScroll.toolbarPlacement([nil, nil], at: 0.5, width: width) == nil)
        #expect(PaneScroll.toolbarPlacement([], at: 0, width: width) == nil)
    }

    @MainActor
    @Test func paneFocusPrunesRemovedPanesAndTracksKeyboardOwnership() {
        let focus = PaneFocus()
        focus.setComposer(ComposerRoom(height: 110), for: .pane(1))
        focus.setComposer(ComposerRoom(height: 140), for: .pane(2))
        let input = TerminalInput()
        focus.setChatKeyboard(.pane(2), up: true, input: input)
        #expect(focus.keyboardUp(with: input))
        focus.prune(keeping: [.pane(1)], input: input)
        #expect(focus.composers == [.pane(1): ComposerRoom(height: 110)])
        #expect(focus.focusedChat == nil)
        #expect(!focus.keyboardUp(with: input))

        let host = DeviceKey(hex: String(repeating: "01", count: 32))
        let first = TerminalKey(host: host, terminal: "t1")
        input.activate(first)
        #expect(input.focus == first)
        input.putAway()
        #expect(input.away)
        input.showKeyboard()
        #expect(!input.away && input.focus == first)
    }

    /// The split tab of the layout `update-layout.json` captured, its terminal `term_1` beside a
    /// chat, as its page moves through it, with its terminals.
    @MainActor
    private func splitTab() throws -> PaneFocus.Context {
        let (key, layout) = try followed("update-layout.json")
        let terminal = SessionID.terminal(TerminalKey(host: key.host, terminal: "term_1"))
        let mac = try #require(MacTab(showing: terminal, in: layout, key: key))
        let phone = Phone(
            folder: URL(fileURLWithPath: "/tmp/koyo-pane-focus-tests"),
            name: "Test",
            release: "0.1.0",
            commit: "0000000",
            clock: ContinuousClock()
        )
        return PaneFocus.Context(tab: SessionTab(mac), terminals: PaneTerminals(phone: phone))
    }

    /// The chat pane of `tab`.
    private func chat(of tab: SessionTab) throws -> TabPane {
        try #require(tab.panes.first { tab.info($0)?.chat != nil })
    }

    @MainActor
    @Test func aSwipeFromAChatWithTheKeyboardUpCarriesItToTheTerminal() throws {
        let context = try splitTab()
        let input = context.terminals.input
        let chat = try chat(of: context.tab)
        let terminal = TerminalKey(host: context.tab.host, terminal: "term_1")
        let focus = PaneFocus()
        focus.transition(to: .pane(chat), in: context, phase: .landed)
        #expect(!focus.keyboard(of: chat, with: input), "a chat opens with it down")
        focus.setChatKeyboard(chat, up: true, input: input)
        focus.transition(to: .pane(.pane(1)), in: context, phase: .preparing)
        #expect(input.takesKeyboard(terminal), "swiped to with the keyboard up, it takes it")
        #expect(focus.keyboardUp(with: input) && focus.focusedChat == nil)
    }

    @MainActor
    @Test func aChatsKeyboardComesBackWithTheScreenOnlyIfItWasUpAsItLeft() throws {
        let context = try splitTab()
        let input = context.terminals.input
        let chat = try chat(of: context.tab)
        let focus = PaneFocus()
        focus.transition(to: .pane(chat), in: context, phase: .landed)
        focus.setChatKeyboard(chat, up: true, input: input)
        input.putAway()
        #expect(
            !focus.keyboard(of: chat, with: input),
            "a screen that left gives nothing the keyboard"
        )
        input.bringBack()
        #expect(focus.keyboard(of: chat, with: input), "up as the screen left, it comes back up")
        focus.setChatKeyboard(chat, up: false, input: input)
        input.putAway()
        input.bringBack()
        #expect(!focus.keyboard(of: chat, with: input), "down as the screen left, it stays down")
    }
}
