import SwiftUI
import Testing
import UIKit

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// A chat made from the phone shows its page, its prompt ready to type in, in a repository that had
/// no session open before it: whichever comes first, the host's answer that made it or the host's
/// list that names it, and whatever the home keeps of the sessions.
extension ScreenTests {
    /// When the host's list names the chat made, against the answer that opens it.
    enum Listed: CaseIterable {
        case before, after
    }

    @Test(.timeLimit(.minutes(1)), arguments: Listed.allCases, [HomeDisplay.list, .overview])
    func newChatShowsItsPrompt(listed: Listed, display: HomeDisplay) async throws {
        try await made(listed: listed, display: display, shown: .all)
    }

    @Test(.timeLimit(.minutes(1)), arguments: [HomeDisplay.list, .overview])
    func newChatShowsItsPromptWhileTheHomeKeepsTerminalsAlone(display: HomeDisplay) async throws {
        try await made(listed: .after, display: display, shown: .terminals) { space, chat in
            #expect(space.navigator.shown == .terminals, "the home's filter changed")
            space.settle(at: 1)
            let out = try await Screen.waitUntil { space.settled == .repo }
            #expect(out, "the space didn't zoom out")
            #expect(space.directory.place(of: chat) == nil, "the overview lists a chat")
            #expect(space.page?.name == "koyo", "the overview stands on no page of a terminal")
        }
    }

    @Test(.timeLimit(.minutes(1)))
    func newTerminalBelowOverviewFoldOpensFully() async throws {
        try await withHomeDisplay(.overview) {
            let phone = Given.phone(taking: try Given.home())
            let host = try Given.macbook()
            let base = try #require(phone.terminalLists[host]?.first)
            let existing = (1...8).map { terminal("term_\($0)", name: "zsh-\($0)", like: base) }
            phone.take(.update(.terminals(host: host, terminals: existing)))
            let created = terminal("term_made", name: "zsh-9", like: base)
            let frame = try TerminalScreen.frame(
                of: created.record.handle,
                on: host,
                cols: 40,
                lines: ["-> colosso git:(main) "]
            )
            let list = Update.terminals(host: host, terminals: existing + [created])
            let navigator = Navigator(phone: phone)
            let space = Space(phone: phone, navigator: navigator)
            let home = Home(space: space, navigator: navigator, display: .overview)
                .environment(navigator)
                .environment(phone)

            try await Screen.host(home, look: .dark) { window in
                try await Task.sleep(for: .milliseconds(200))
                let route = Route.terminal(host, created.record)
                navigator.open(route)
                try await Task.sleep(for: .milliseconds(200))
                phone.take(.update(list))
                phone.take(.frames([frame]))
                let settled = try await Screen.waitUntil(timeout: .seconds(3)) {
                    space.settled == .session
                }
                #expect(settled, "never settled on new terminal")
                #expect(space.upClose && !space.zoomedOut && space.motion.progress == 0)
                try await Task.sleep(for: .milliseconds(250))
                let image = Screen.drawing(of: window)
                let bytes = try #require(Screen.pixels(of: image))
                let width = Int(image.size.width)
                let height = Int(image.size.height)
                let midX = width / 2
                var bright = 0
                for y in 200..<max(200, height - 100) {
                    let at = (y * width + midX) * 4
                    if bytes[at] > 180, bytes[at + 1] > 180, bytes[at + 2] > 180 {
                        bright += 1
                    }
                }
                #expect(
                    bright == 0,
                    "terminal card stayed clipped with \(bright) bright ring/caption pixels"
                )
            }
        }
    }

    @Test(.timeLimit(.minutes(1)))
    func newSessionFromUpCloseSpawnsThenSlidesIn() async throws {
        try await withHomeDisplay(.overview) {
            let phone = Given.phone(taking: try Given.home())
            let host = try Given.macbook()
            let before = try #require(phone.terminalLists[host])
            let first = try #require(before.first)
            let created = terminal("term_slide", name: "zsh-2", like: first)
            let navigator = Navigator(phone: phone)
            let space = Space(phone: phone, navigator: navigator)
            let home = Home(space: space, navigator: navigator, display: .overview)
                .environment(navigator)
                .environment(phone)

            try await Screen.host(home, look: .dark) { _ in
                space.openUpClose(.terminal(host, first.record), covered: true)
                let opened = try await Screen.waitUntil {
                    space.settled == .session && space.captureSnapshot != nil
                }
                #expect(opened, "initial session never mounted snapshot anchor")

                let route = Route.terminal(host, created.record)
                navigator.open(route)
                phone.take(.update(.terminals(host: host, terminals: before + [created])))

                let startedSlide = try await Screen.waitUntil(timeout: .seconds(2)) {
                    space.outgoingSlide != nil
                }
                #expect(startedSlide, "expected outgoing snapshot for up-close slide")

                let landed = try await Screen.waitUntil(timeout: .seconds(3)) {
                    space.settled == .session && space.outgoingSlide == nil
                        && space.motion.slide == 0
                }
                #expect(landed, "up-close slide did not settle cleanly")
                #expect(space.focus == route.session)
            }
        }
    }

    @Test(.timeLimit(.minutes(1)))
    func splitPaneSpawnsNewPaneThenSlidesToIt() async throws {
        let harness = try splitTabHarness(layout: "update-layout", openTerminal: true)
        let splitUpdate = try Given.layout(
            "update-layout-split",
            terminal: harness.terminalHandle,
            chat: harness.threadID
        )
        guard case .layout(_, _, let splitLayout?) = splitUpdate else {
            throw Given.Unexpected(file: "update-layout-split")
        }
        let newPane = try #require(
            splitLayout.tabs.first?.panes.first { ![1, 2].contains($0.pane) }?.pane
        )

        try await Screen.host(harness.root, look: .dark) { window in
            var pager: UIScrollView?
            let ready = try await Screen.waitUntil {
                pager = Screen.firstDescendant(of: UIScrollView.self, in: window) {
                    $0.contentSize.width > $0.bounds.width + 50
                }
                return pager != nil
            }
            #expect(ready, "split pager did not mount")
            let scroll = try #require(pager)
            let width = scroll.bounds.width
            #expect(scroll.contentOffset.x < 1, "expected pager at initial pane 0")

            harness.navigator.panes.show(newPane, of: harness.layoutKey)
            harness.phone.take(.update(splitUpdate))

            var sawIntermediate = false
            let landed = try await Screen.waitUntil(timeout: .seconds(3), poll: .milliseconds(8)) {
                let x = scroll.contentOffset.x
                if x > 10, x < width - 10 { sawIntermediate = true }
                return abs(x - width) < 1 && !scroll.isDecelerating
                    && scroll.contentSize.width > width * 2 + 50
            }
            #expect(landed, "pager did not land on newly split pane: x=\(scroll.contentOffset.x)")
            #expect(sawIntermediate, "pager snapped without sliding to newly split pane")
        }
    }

    private func terminal(
        _ handle: String,
        name: String,
        like base: TerminalSummary
    ) -> TerminalSummary {
        TerminalSummary(
            record: TerminalRecord(
                status: .idle,
                statusReason: "prompt",
                handle: handle,
                worktree: base.record.worktree,
                name: name,
                title: nil,
                cwd: base.record.cwd
            ),
            preview: "colosso git:(main)"
        )
    }

    /// Makes a chat in the repository with no session, on a phone whose home shows as `display` and
    /// keeps `shown`, checks its prompt has the keyboard in sight, then runs `after`.
    private func made(
        listed: Listed,
        display: HomeDisplay,
        shown: Directory.Shown,
        after: (Space, SessionID) async throws -> Void = { _, _ in }
    ) async throws {
        try await withHomeDisplay(display) {
            let phone = Given.phone(taking: try Given.home())
            let host = try Given.macbook()
            let before = try #require(phone.threads[host])
            let quiet = try #require(phone.projects.first { $0.name == "site" }?.worktrees.first)
            let chat = ThreadSummary(
                id: "made",
                cwd: quiet.path,
                title: "",
                provider: .claude,
                status: .idle,
                unread: false,
                tabOpen: true
            )
            let list = Update.threads(host: host, threads: [chat] + before)
            let navigator = Navigator(phone: phone)
            navigator.shown = shown
            let space = Space(phone: phone, navigator: navigator)
            let home = Home(space: space, navigator: navigator, display: display)
                .environment(navigator)
                .environment(phone)

            try await Screen.host(home) { window in
                try await Task.sleep(for: .milliseconds(200))
                if listed == .before { phone.take(.update(list)) }
                let route = Route.chat(host, ChatRef(id: chat.id, made: true))
                navigator.open(route)
                if listed == .after {
                    try await Task.sleep(for: .milliseconds(200))
                    phone.take(.update(list))
                }
                let ready = try await Screen.waitUntil {
                    guard let prompt = Screen.firstDescendant(of: UITextView.self, in: window)
                    else {
                        return false
                    }
                    return window.bounds.contains(prompt.convert(prompt.bounds, to: window))
                        && prompt.isFirstResponder && space.settled == .session
                }
                #expect(
                    ready,
                    "no prompt to type in: at \(space.heading), tab \(space.focus as Any)"
                )
                try await after(space, route.session)
            }
        }
    }

    /// The home's two displays as `HomeView` lays them out: the space, which the list covers until
    /// a session shows up close.
    private struct Home: View {
        let space: Space
        let navigator: Navigator
        let display: HomeDisplay

        var body: some View {
            NavigationStack {
                TabSpace(
                    space: space,
                    covered: display == .list && !navigator.upClose,
                    failures: [:]
                ) { _, _ in }
            }
            .background {
                GeometryReader { window in
                    Color.clear
                        .onChange(of: window.safeAreaInsets.top, initial: true) { _, now in
                            space.status = now
                        }
                }
            }
        }
    }
}
