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
        let home = try Given.home()
        let phone = Given.phone(taking: home)
        let host = try Given.macbook()
        let listedThread = try #require(phone.threads[host]?.first)
        let listedTerminal = try #require(phone.terminalLists[host]?.first)
        let layoutUpdate = try Given.layout(
            terminal: listedTerminal.record.handle,
            chat: listedThread.id
        )
        guard case .layout(_, let worktreeID, let layout?) = layoutUpdate else {
            Issue.record("missing layout fixture")
            return
        }
        phone.take(.update(layoutUpdate))
        let key = LayoutKey(host: host, worktree: worktreeID)
        let tab = try #require(
            MacTab(
                showing: .chat(ChatKey(host: host, thread: listedThread.id)),
                in: layout,
                key: key
            )
        )
        let navigator = Navigator(phone: phone)
        let space = Space(phone: phone, navigator: navigator)
        space.openUpClose(.chat(host, ChatRef(id: listedThread.id, made: false)), covered: true)
        let root = NavigationStack {
            TabSpace(space: space, covered: false, failures: [:]) { _, _ in }
        }
        .environment(navigator)
        .environment(phone)
        try await Screen.host(root) { window in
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
                    navigator.panes.shown.shown(in: tab) == pane
                        && (onTerminal
                            ? scroll.contentOffset.x < 10 && terminal.isFirstResponder
                            : scroll.contentOffset.x > 100 && chatInput.isFirstResponder)
                }
                if onTerminal {
                    try await Task.sleep(for: .milliseconds(150))
                }
                let detail =
                    "\(label): shown=\(navigator.panes.shown.shown(in: tab)) x=\(scroll.contentOffset.x) termFR=\(terminal.isFirstResponder) textFR=\(chatInput.isFirstResponder) kb=\(space.motion.bottom)"
                #expect(navigator.panes.shown.shown(in: tab) == pane, "\(detail)")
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

            navigator.panes.show(2, of: key)
            try await expectSettled(pane: 2, onTerminal: false, label: "switch back to chat")

            navigator.panes.show(1, of: key)
            try await expectSettled(pane: 1, onTerminal: true, label: "switch to terminal")
        }
    }
}
