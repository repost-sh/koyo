import SwiftUI
import Testing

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

    @Test func chat() async throws {
        let phone = Given.phone(taking: try Given.home())
        let session = try await Given.chat(on: phone)
        let page = ChatPage(
            tab: ChatTab(session: session),
            insets: EdgeInsets(),
            composer: 1,
            follows: true
        )
        try await Screen.check("chat", page.environment(phone))
    }

    @Test func overview() async throws {
        let phone = Given.phone(taking: try Given.home())
        _ = try await Given.chat(on: phone)
        let defaults = UserDefaults.standard
        defaults.set(HomeDisplay.overview.rawValue, forKey: Preferences.homeDisplay.key)
        defer { defaults.removeObject(forKey: Preferences.homeDisplay.key) }
        try await Screen.check("overview", HomeView(phone: phone).environment(phone))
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
            title: listed.record.name,
            worktree: nil,
            insets: EdgeInsets(),
            show: { _ in }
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
}
