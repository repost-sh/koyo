import SwiftUI
import Testing

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// How the home says what goes on in its sessions: each sign alone, and the dot beside a spinner;
/// and what each space not shown says of its projects, by its mark in the bar.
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

    /// Three spaces of a Mac's: the one shown with no project, one whose project has a chat at
    /// work and another waiting for the person, and one whose project has a chat waiting.
    @Test func spaces() async throws {
        let phone = Given.phone(taking: try Given.home())
        let host = try Given.macbook()
        let koyo = try #require(phone.projects.first { $0.name == "koyo" })
        let site = try #require(phone.projects.first { $0.name == "site" })
        let chat = { (title: String, project: Project, activity: Activity) in
            ThreadSummary(
                id: title,
                cwd: project.worktrees.first?.path ?? "",
                title: title,
                provider: .claude,
                unread: false,
                tabOpen: true,
                activity: activity
            )
        }
        phone.take(
            .update(
                .threads(
                    host: host,
                    threads: [
                        chat("At work", koyo, Activity(work: Work(turn: true))),
                        chat("Asks", koyo, Activity(attention: .needsYou)),
                        chat("Waits", site, Activity(attention: .needsYou)),
                    ]
                )
            )
        )
        let space = { (id: UInt64, name: String, projects: [Project]) in
            MacSpace(
                id: id,
                name: name,
                projects: projects.map { MacSpace.Placed(key: $0.key, worktrees: []) }
            )
        }
        let sidebar = MacSidebar(
            spaces: [
                space(1, "Quiet", []), space(2, "Koyo", [koyo]), space(3, "Site", [site]),
            ],
            shown: 1
        )
        phone.take(.update(.sidebar(host: host, sidebar: sidebar)))
        let home = HomeView(phone: phone).environment(phone).environment(\.scenePhase, .inactive)
        try await Screen.check("spaces", home)
    }
}
