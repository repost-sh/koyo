import SwiftUI
import Testing
import UIKit

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// How each of the phone's screens looks, light and dark, as `Screen` checks it.
@MainActor
@Suite(.serialized)
struct ScreenTests {
    @Test func firstLaunch() async throws {
        try await Screen.check("first-launch", FirstLaunchView {})
    }

    @Test func join() async throws {
        let phone = Given.phone(taking: [.state(.alone)])
        try await Screen.check("join", JoinView().environment(phone))
    }

    @Test func home() async throws {
        let phone = Given.phone(taking: try Given.home())
        try await Screen.check("home", HomeView(phone: phone).environment(phone))
    }

    @Test func devices() async throws {
        let phone = Given.phone(taking: [try Given.pool()])
        try await Screen.check("devices", NavigationStack { DevicesView() }.environment(phone))
    }

    /// A chat, its rows those of an agent's work; and one a stop left with a message in its
    /// queue: the message waits at the chat's end, and the composer says it waits for a person.
    @Test(arguments: [("chat", "update-thread-work"), ("chat-held", "update-thread-held")])
    func chat(screen: String, capture: String) async throws {
        let phone = Given.phone(taking: try Given.home())
        let session = try await Given.chat(on: phone, as: capture)
        try await Screen.check(screen, Self.page(of: session, on: phone))
    }

    /// A waiting message being changed where it shows: what it's written to say in its bubble,
    /// with Cancel and Save under it in place of what's done with it.
    @Test func chatEditing() async throws {
        let phone = Given.phone(taking: try Given.home())
        let session = try await Given.chat(on: phone, as: "update-thread-held")
        guard case .queued(let waiting) = session.rows.last?.shows else {
            Issue.record("the chat's last row isn't a waiting message")
            return
        }
        session.edit(queued: waiting)
        session.write(queued: "And the tests, on every platform?")
        try await Screen.check("chat-editing", Self.page(of: session, on: phone))
    }

    /// The page of the chat `session` up close, as its tab shows it.
    private static func page(of session: ChatSession, on phone: Phone) -> some View {
        ChatPage(
            tab: ChatTab(phone: phone, session: session),
            insets: EdgeInsets(),
            composer: 1,
            follows: true
        )
        .environment(phone)
    }

    @Test func overview() async throws {
        let phone = Given.phone(taking: try Given.home())
        _ = try await Given.chat(on: phone)
        try await withHomeDisplay(.overview) {
            try await Screen.check("overview", HomeView(phone: phone).environment(phone))
        }
    }

    @Test func settings() async throws {
        let phone = Given.phone(taking: [try Given.pool()])
        try await Screen.check("settings", SettingsView().environment(phone))
    }

    @Test func terminal() async throws {
        let phone = Given.phone(taking: try Given.home())
        let host = try Given.macbook()
        let listed = try #require(phone.terminalLists[host]?.first)
        let screen = try TerminalScreen.frame(
            of: listed.record.handle,
            on: host,
            cols: 40,
            lines: ["$ echo koyo-$((40+2))", "koyo-42", "$ "]
        )
        phone.take(.frames([screen]))
        let page = TerminalPage(
            tab: TerminalTab(phone: phone, host: host, record: listed.record),
            worktree: nil,
            insets: EdgeInsets()
        )
        try await Screen.check(
            "terminal",
            page.environment(Navigator(phone: phone)).environment(phone)
        )
    }

    @Test func newWorktree() async throws {
        let phone = Given.phone(taking: try Given.home())
        let project = try #require(phone.projects.first)
        let checkout = try #require(project.worktrees.first)
        let sheet = NewWorktreeSheet(
            ask: NewWorktreeAsk(phone: phone, project: project, checkout: checkout),
            opened: { _, _ in }
        )
        try await Screen.check(
            "new-worktree",
            sheet.environment(Navigator(phone: phone)).environment(phone)
        )
    }

    @Test func deleteWorktree() async throws {
        let phone = Given.phone(taking: try Given.home())
        let project = try #require(phone.projects.first)
        let checkout = try #require(project.worktrees.first)
        let side = try #require(project.worktrees.last)
        let sheet = DeleteWorktreeSheet(
            ask: DeleteWorktreeAsk(phone: phone, worktree: side, checkout: checkout),
            deleted: { _ in }
        )
        try await Screen.check("delete-worktree", sheet.environment(phone))
    }

    @Test func splitPaneKeyboardHandoffFromChatToTerminalStaysOnTerminal() async throws {
        let harness = try splitTabHarness(layout: "update-layout", openTerminal: false)
        let tab = SessionTab(
            try #require(
                MacTab(
                    showing: .chat(ChatKey(host: harness.host, thread: harness.threadID)),
                    in: harness.layout,
                    key: harness.layoutKey
                )
            )
        )
        try await Screen.host(harness.root) { window in
            var textView: UITextView?
            var terminalView: TerminalView?
            var pager: UIScrollView?
            _ = try await Screen.waitUntil {
                textView = Screen.firstDescendant(of: UITextView.self, in: window)
                terminalView = Screen.firstDescendant(of: TerminalView.self, in: window)
                pager = Screen.firstDescendant(of: UIScrollView.self, in: window) {
                    $0.contentSize.width > $0.bounds.width + 50
                }
                return textView != nil && terminalView != nil && pager != nil
            }
            let chatInput = try #require(textView)
            let terminal = try #require(terminalView)
            let scroll = try #require(pager)

            @MainActor
            func expectSettled(pane: UInt64, onTerminal: Bool, label: String) async throws {
                _ = try await Screen.waitUntil {
                    harness.navigator.panes.shown.pane(of: tab) == pane
                        && (onTerminal
                            ? scroll.contentOffset.x < 10 && terminal.isFirstResponder
                            : scroll.contentOffset.x > 100 && chatInput.isFirstResponder)
                }
                if onTerminal {
                    try await Task.sleep(for: .milliseconds(150))
                }
                let detail =
                    "\(label): shown=\(harness.navigator.panes.shown.pane(of: tab)) x=\(scroll.contentOffset.x) termFR=\(terminal.isFirstResponder) textFR=\(chatInput.isFirstResponder) kb=\(harness.space.motion.bottom)"
                #expect(harness.navigator.panes.shown.pane(of: tab) == pane, "\(detail)")
                #expect(
                    onTerminal ? scroll.contentOffset.x < 10 : scroll.contentOffset.x > 100,
                    "\(detail)"
                )
                #expect(
                    onTerminal ? terminal.isFirstResponder : chatInput.isFirstResponder,
                    "\(detail)"
                )
            }

            chatInput.becomeFirstResponder()
            try await expectSettled(pane: 2, onTerminal: false, label: "initial chat focus")

            scroll.setContentOffset(.zero, animated: true)
            try await expectSettled(pane: 1, onTerminal: true, label: "scroll to terminal")

            harness.navigator.panes.show(2, of: harness.layoutKey)
            try await expectSettled(pane: 2, onTerminal: false, label: "switch back to chat")

            harness.navigator.panes.show(1, of: harness.layoutKey)
            try await expectSettled(pane: 1, onTerminal: true, label: "switch to terminal")
        }
    }

    @Test func sharedKeyBarStaysFixedAcrossTerminalSwipesAndSlidesAwayForChat() async throws {
        let harness = try splitTabHarness(layout: "update-layout-split", openTerminal: true)
        try await Screen.host(harness.root) { window in
            var terminalView: TerminalView?
            var pager: UIScrollView?
            _ = try await Screen.waitUntil {
                terminalView = Screen.firstDescendant(of: TerminalView.self, in: window)
                pager = Screen.firstDescendant(of: UIScrollView.self, in: window) {
                    $0.contentSize.width > $0.bounds.width * 2 + 50
                }
                return terminalView != nil && pager != nil
            }
            let terminal = try #require(terminalView)
            let scroll = try #require(pager)
            let width = scroll.bounds.width

            terminal.becomeFirstResponder()
            var toolbarHost: UIView?
            let appeared = try await Screen.waitUntil {
                guard terminal.isFirstResponder,
                    let bar = Screen.firstDescendant(
                        of: UIView.self,
                        in: window,
                        where: { $0.accessibilityIdentifier == "pane-toolbar" }
                    )
                else { return false }
                toolbarHost = bar
                return !bar.isHidden
            }
            #expect(appeared, "shared key bar did not appear when terminal took focus")
            let bar = try #require(toolbarHost)
            let initialX = bar.convert(bar.bounds, to: window).minX

            let allToolbars = Screen.descendants(of: UIView.self, in: window) {
                $0.accessibilityIdentifier == "pane-toolbar"
            }
            #expect(allToolbars.count == 1, "expected one shared key bar across terminal panes")

            scroll.contentOffset = CGPoint(x: width * 0.5, y: 0)
            let midTerminalsX = bar.convert(bar.bounds, to: window).minX
            #expect(
                abs(midTerminalsX - initialX) < 1,
                "key bar moved horizontally across terminal swipe: \(initialX) -> \(midTerminalsX)"
            )
            #expect(!bar.isHidden)

            scroll.contentOffset = CGPoint(x: width * 1.5, y: 0)
            let toChatX = bar.convert(bar.bounds, to: window).minX
            #expect(
                toChatX < initialX - width * 0.4,
                "key bar should slide left with terminal when swiping to chat: \(initialX) -> \(toChatX)"
            )

            scroll.contentOffset = CGPoint(x: width * 2, y: 0)
            #expect(bar.isHidden, "key bar should be hidden on the chat pane")
        }
    }

    @Test func overviewBlursStayActiveAcrossRowCountsAndScrollPositions() async throws {
        try await withHomeDisplay(.overview) {
            for (rows, scrollToBottom) in [(1, false), (3, false), (5, true)] {
                let phone = Given.phone(taking: try Given.home())
                let host = try Given.macbook()
                let base = try #require(phone.terminalLists[host]?.first)
                let terminals = (0..<(rows * 2)).map { idx in
                    TerminalSummary(
                        record: TerminalRecord(
                            status: .idle,
                            statusReason: "prompt",
                            handle: "term_\(idx)",
                            worktree: base.record.worktree,
                            name: "row \(idx / 2 + 1) #\(idx + 1)",
                            title: nil,
                            cwd: base.record.cwd
                        ),
                        preview: "row \(idx / 2 + 1)"
                    )
                }
                phone.take(.update(.terminals(host: host, terminals: terminals)))
                phone.take(.update(.threads(host: host, threads: [])))

                try await Screen.host(HomeView(phone: phone).environment(phone), look: .dark) {
                    window in
                    let ready = try await Screen.waitUntil {
                        Self.activeEdgeEffects(in: window).count >= 2
                    }
                    #expect(ready, "expected active top and bottom overview blurs for \(rows) rows")
                    if scrollToBottom,
                        let gridScroll = Screen.firstDescendant(
                            of: UIScrollView.self,
                            in: window,
                            where: {
                                $0.isUserInteractionEnabled
                                    && $0.contentSize.height > $0.bounds.height + 10
                            }
                        )
                    {
                        let maxY = max(0, gridScroll.contentSize.height - gridScroll.bounds.height)
                        gridScroll.setContentOffset(CGPoint(x: 0, y: maxY), animated: false)
                        window.layoutIfNeeded()
                        try await Task.sleep(for: .milliseconds(100))
                    }
                    let effects = Self.activeEdgeEffects(in: window)
                    let hasTop = effects.contains {
                        $0.minY <= 1 && $0.height >= window.safeAreaInsets.top
                    }
                    let hasBottom = effects.contains { $0.maxY >= window.bounds.height - 1 }
                    #expect(
                        hasTop,
                        "missing status-bar blur for \(rows) rows (bottom=\(scrollToBottom))"
                    )
                    #expect(
                        hasBottom,
                        "missing bottom blur for \(rows) rows (bottom=\(scrollToBottom))"
                    )
                }
            }
        }
    }

    @Test func splitTabTopBlurDoesNotCoverTerminalOrMinimap() async throws {
        let harness = try splitTabHarness(layout: "update-layout", openTerminal: false)
        try await Screen.host(harness.root, look: .dark) { window in
            let chatReady = try await Screen.waitUntil {
                Self.activeEdgeEffects(in: window).contains { $0.minY <= 1 }
            }
            #expect(chatReady, "expected chat header blur")

            harness.navigator.panes.show(1, of: harness.layoutKey)
            let landed = try await Screen.waitUntil {
                guard
                    let pager = Screen.firstDescendant(
                        of: UIScrollView.self,
                        in: window,
                        where: { $0.contentSize.width > $0.bounds.width + 50 }
                    )
                else { return false }
                return pager.contentOffset.x < 0.5 && !pager.isDecelerating
            }
            #expect(landed, "expected pager to settle on terminal pane")

            let terminal = try #require(Screen.firstDescendant(of: TerminalView.self, in: window))
            let terminalRect = terminal.convert(terminal.bounds, to: window)
            let onScreenTopBlurs = Self.activeEdgeEffects(in: window).filter { rect in
                rect.minY <= 1 && rect.minX < window.bounds.maxX - 1
            }
            #expect(
                onScreenTopBlurs.isEmpty,
                "terminal pane should have no active top blur covering row 1 (\(terminalRect)): \(onScreenTopBlurs)"
            )
        }
    }

    func withHomeDisplay(_ display: HomeDisplay, perform: () async throws -> Void) async throws {
        let defaults = UserDefaults.standard
        defaults.set(display.rawValue, forKey: Preferences.homeDisplay.key)
        defer { defaults.removeObject(forKey: Preferences.homeDisplay.key) }
        try await perform()
    }

    private static func activeEdgeEffects(in window: UIWindow) -> [CGRect] {
        Screen.descendants(of: UIView.self, in: window) { view in
            String(describing: type(of: view)).contains("ScrollEdgeEffectView")
                && !view.isHidden
                && view.alpha > 0.5
        }
        .map { $0.convert($0.bounds, to: window) }
    }

    struct SplitTabHarness {
        let phone: Phone
        let host: DeviceKey
        let terminalHandle: String
        let threadID: String
        let layoutKey: LayoutKey
        let layout: MacLayout
        let navigator: Navigator
        let space: Space
        let root: AnyView
    }

    func splitTabHarness(layout name: String, openTerminal: Bool) throws -> SplitTabHarness {
        let phone = Given.phone(taking: try Given.home())
        let host = try Given.macbook()
        let listedThread = try #require(phone.threads[host]?.first)
        let listedTerminal = try #require(phone.terminalLists[host]?.first)
        let layoutUpdate = try Given.layout(
            name,
            terminal: listedTerminal.record.handle,
            chat: listedThread.id
        )
        guard case .layout(_, let worktreeID, let layout?) = layoutUpdate else {
            throw Given.Unexpected(file: name)
        }
        phone.take(.update(layoutUpdate))
        let navigator = Navigator(phone: phone)
        let space = Space(phone: phone, navigator: navigator)
        if openTerminal {
            space.openUpClose(.terminal(host, listedTerminal.record), covered: true)
        } else {
            space.openUpClose(.chat(host, ChatRef(id: listedThread.id, made: false)), covered: true)
        }
        let root = AnyView(
            NavigationStack {
                TabSpace(space: space, covered: false, failures: [:]) { _, _ in }
            }
            .background {
                GeometryReader { window in
                    Color.clear
                        .onChange(of: window.safeAreaInsets.top, initial: true) { _, now in
                            space.status = now
                        }
                }
            }
            .environment(navigator)
            .environment(phone)
        )
        return SplitTabHarness(
            phone: phone,
            host: host,
            terminalHandle: listedTerminal.record.handle,
            threadID: listedThread.id,
            layoutKey: LayoutKey(host: host, worktree: worktreeID),
            layout: layout,
            navigator: navigator,
            space: space,
            root: root
        )
    }
}
