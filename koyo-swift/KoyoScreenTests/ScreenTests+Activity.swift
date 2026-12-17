import SwiftUI
import Testing

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// How the home says what goes on in its sessions: each sign alone, and the dot beside a spinner.
extension ScreenTests {
    @Test func activity() async throws {
        let phone = Given.phone(taking: try Given.home())
        let host = try Given.macbook()
        let worktree = try #require(phone.projects.first?.worktrees.first)
        let going: [(String, Activity)] = [
            ("A turn at work", Activity(work: Work(turn: true))),
            ("Three subagents", Activity(work: Work(beside: Beside(subagents: 3)))),
            ("Left in the background", Activity(work: Work(beside: Beside(tasks: 1)))),
            ("Finished", Activity(attention: .unread)),
            (
                "Asks while two subagents work",
                Activity(work: Work(beside: Beside(subagents: 2)), attention: .needsYou)
            ),
            ("Nothing to say", Activity()),
        ]
        let threads = going.map { title, activity in
            ThreadSummary(
                id: title,
                cwd: worktree.path,
                title: title,
                provider: .claude,
                unread: activity.attention == .unread,
                tabOpen: true,
                activity: activity
            )
        }
        phone.take(.update(.threads(host: host, threads: threads)))
        let home = HomeView(phone: phone).environment(phone).environment(\.scenePhase, .inactive)
        try await Screen.check("activity", home)
    }
}
