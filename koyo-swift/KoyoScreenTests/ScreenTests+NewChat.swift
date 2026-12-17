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
        }
    }
}
