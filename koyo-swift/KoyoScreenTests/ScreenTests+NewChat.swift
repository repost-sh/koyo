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

    @Test(.timeLimit(.minutes(1)), arguments: Listed.allCases)
    func newChatShowsItsPrompt(listed: Listed) async throws {
        try await made(listed: listed, shown: .all)
    }

    @Test(.timeLimit(.minutes(1)))
    func newChatShowsItsPromptWhileTheHomeKeepsTerminalsAlone() async throws {
        try await made(listed: .after, shown: .terminals) { navigator, chat in
            #expect(navigator.shown == .terminals, "the home's filter changed")
            navigator.stack.removeAll()
            let listed = navigator.directory.repos.flatMap(\.places).flatMap(\.sessions)
            #expect(!listed.contains { $0.id == chat }, "the list lists a chat")
        }
    }

    /// A split shows its new pane at once, and the Mac's layout that holds it comes a moment
    /// later, as it does over the network, the phone drawing in between: the pager slides to the
    /// pane once the layout brings it.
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
            splitLayout.tabs.first?.pages.first { ![1, 2].contains($0.pane) }?.pane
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

            let passage = Passage(of: scroll)
            harness.navigator.panes.show(.pane(newPane), of: harness.layoutKey)
            try await Task.sleep(for: .milliseconds(200))
            harness.phone.take(.update(splitUpdate))

            let landed = try await Screen.waitUntil(poll: .milliseconds(8)) {
                let x = scroll.contentOffset.x
                return abs(x - width) < 1 && !scroll.isDecelerating
                    && scroll.contentSize.width > width * 2 + 50
            }
            #expect(landed, "pager did not land on newly split pane: x=\(scroll.contentOffset.x)")
            #expect(
                passage.places.contains { $0 > 10 && $0 < width - 10 },
                "pager snapped without sliding to newly split pane"
            )
        }
    }

    /// Makes a chat in the repository with no session, on a phone whose home keeps `shown`, checks
    /// its prompt has the keyboard in sight on the chat's screen, pushed alone over the list, then
    /// runs `after`.
    private func made(
        listed: Listed,
        shown: Directory.Shown,
        after: (Navigator, SessionID) async throws -> Void = { _, _ in }
    ) async throws {
        let phone = Given.phone(taking: try Given.home())
        let host = try Given.macbook()
        let before = try Given.listed()
        let quiet = try #require(
            Given.projects(of: before).first { $0.name == "site" }?.worktrees.first
        )
        let chat = ThreadSummary(
            id: "made",
            cwd: quiet.path,
            title: "",
            provider: .claude,
            unread: false,
            tabOpen: true
        )
        let list = Update.home(
            Given.rearranged(before) { id, rows in
                id == quiet.id ? [.session(.chat(host: host, chat), toGroup: nil)] + rows : rows
            }
        )
        let navigator = Navigator(phone: phone)
        navigator.shown = shown
        let home = HomeStack(navigator: navigator).environment(phone)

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
                    && prompt.isFirstResponder && navigator.stack == [route]
            }
            #expect(ready, "no prompt to type in: the stack holds \(navigator.stack)")
            try await after(navigator, route.session)
        }
    }
}

/// The places across its pages a pager passes through, each as it's there: what tells a slide from
/// a jump however seldom a busy Mac lets the test look.
@MainActor
private final class Passage {
    private(set) var places: [CGFloat] = []
    private weak var pager: UIScrollView?
    private var following: NSKeyValueObservation?

    init(of pager: UIScrollView) {
        self.pager = pager
        following = pager.observe(\.contentOffset) { [weak self] _, _ in
            MainActor.assumeIsolated { self?.passed() }
        }
    }

    private func passed() {
        guard let pager else { return }
        places.append(pager.contentOffset.x)
    }
}
