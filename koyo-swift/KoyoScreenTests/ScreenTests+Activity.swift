import SwiftUI
import Testing

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// How the home says what goes on in its sessions: each sign alone, and the dot beside a spinner;
/// and what each space not shown says of its projects, by its mark in the bar.
extension ScreenTests {
    @Test func activity() async throws {
        let listed = try Given.listed()
        let host = try Given.macbook()
        let worktree = try #require(Given.projects(of: listed).first?.worktrees.first)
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
        let arranged = Given.rearranged(listed) { id, rows in
            guard id == worktree.id else { return rows }
            let chats = threads.map { HomeRow.session(.chat(host: host, $0), toGroup: nil) }
            let terminals = rows.filter { row in
                row.sessions.allSatisfy { if case .terminal = $0 { true } else { false } }
            }
            return chats + terminals
        }
        let phone = Given.phone(taking: [try Given.member(), .home(arranged)])
        let home = HomeView(phone: phone).environment(phone).environment(\.scenePhase, .inactive)
        try await Screen.check("activity", home)
    }

    /// Three spaces of a Mac's: the one shown with no project, one whose project has a chat at
    /// work and another waiting for the person, and one whose project has a chat waiting; and then
    /// with the Mac called again, which the pill says over the marks.
    @Test func spaces() async throws {
        let listed = try Given.listed()
        let host = try Given.macbook()
        let projects = Given.projects(of: listed)
        let koyo = try #require(projects.first { $0.name == "koyo" })
        let site = try #require(projects.first { $0.name == "site" })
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
        let open = [
            koyo.worktrees.first?.id: [
                chat("At work", koyo, Activity(work: Work(turn: true))),
                chat("Asks", koyo, Activity(attention: .needsYou)),
            ],
            site.worktrees.first?.id: [chat("Waits", site, Activity(attention: .needsYou))],
        ]
        let going = Given.rearranged(listed) { id, rows in
            let terminals = rows.filter { row in
                row.sessions.allSatisfy { if case .terminal = $0 { true } else { false } }
            }
            let chats = (open[id] ?? []).map {
                HomeRow.session(.chat(host: host, $0), toGroup: nil)
            }
            return chats + terminals
        }
        let listedProjects = going.spaces.flatMap(\.projects)
        let space = { (id: UInt64, name: String, shown: Bool, names: [String]) in
            HomeSpace(
                id: id,
                name: name,
                shown: shown,
                projects: listedProjects.filter { names.contains($0.name) }
            )
        }
        let spaced = Home(
            spaces: [
                space(1, "Quiet", true, []), space(2, "Koyo", false, ["koyo"]),
                space(3, "Site", false, ["site"]),
            ],
            hosts: going.hosts
        )
        let accounts = try Given.accounts(Given.claudes + [Given.google])
        let phone = Given.phone(taking: [try Given.member(), .home(spaced), accounts])
        let home = HomeView(phone: phone).environment(phone).environment(\.scenePhase, .inactive)
        try await Screen.check("spaces", home)
        let called = Given.phone(taking: [
            try Given.member(), .home(spaced), accounts, try Given.reconnecting(),
        ])
        let calling = HomeView(phone: called).environment(called)
        try await Screen.check(
            "spaces-reconnecting",
            calling.environment(\.scenePhase, .inactive)
        )
    }
}
