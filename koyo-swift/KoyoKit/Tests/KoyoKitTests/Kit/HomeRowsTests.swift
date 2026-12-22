import Foundation
import Testing

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// A worktree's card on the home as the core arranged its rows (`HomeRow`), of the layout
/// `phone_host fixtures` captured of a Mac's app with a tab of a chat beside a terminal group:
/// each row drawn as it came, a tab's holding the sessions the filter keeps, and gone when it
/// keeps none; a row opening its tab on the page shown last, else the Mac's; closing it asking of
/// the terminals it ends as the Mac asks; a terminal of a tab moved out of its group or back in
/// it, landing on its page where it went; and Move to Terminal Group the move the core offered.
struct HomeRowsTests {
    private static let name = "update-layout-group.json"

    private struct Unread: Error {}

    private func followed() throws -> (key: LayoutKey, layout: MacLayout) {
        guard
            case .layout(let host, let worktree, let layout?) = try Fixtures.decode(
                Update.self,
                Self.name
            )
        else { throw Unread() }
        return (LayoutKey(host: host, worktree: worktree), layout)
    }

    /// The layout with its last tab, the chat beside the group, the group alone, which the Mac
    /// shows the first terminal of.
    private func groupAlone(_ layout: MacLayout) throws -> MacLayout {
        let last = try #require(layout.tabs.last)
        let grouped = last.pages.filter { $0.group != nil }
        let group = try #require(grouped.first)
        let alone = LayoutTab(layout: .pane(group.pane), pages: grouped, current: 0)
        return MacLayout(mac: layout.mac, tabs: layout.tabs.dropLast() + [alone])
    }

    /// The chat beside the group with the Mac's current page the one at `current`.
    private func besideGroup(_ layout: MacLayout, current: Int?) throws -> MacLayout {
        let last = try #require(layout.tabs.last)
        let shown = LayoutTab(layout: last.layout, pages: last.pages, current: current)
        return MacLayout(mac: layout.mac, tabs: layout.tabs.dropLast() + [shown])
    }

    /// The Mac `koyo-macbook` that lays out the worktree `key` names.
    private func macbook(_ key: LayoutKey) -> Device {
        Device(
            key: key.host,
            name: "koyo-macbook",
            address: "100.1.1.2:6278",
            build: Build(release: "1.0.0", commit: "c"),
            system: .macOS,
            state: .connected,
            services: [:]
        )
    }

    /// The home of the worktree `key` names, its rows `rows`, on the Mac `koyo-macbook`.
    private func home(_ key: LayoutKey, rows: [HomeRow]) -> Home {
        let host = macbook(key)
        let worktree = Worktree(
            id: key.worktree,
            host: key.host,
            path: "/w/koyo",
            head: .branch("main"),
            main: true,
            container: nil,
            said: nil
        )
        let project = Project(
            key: .remote("github.com/me/koyo"),
            name: "koyo",
            worktrees: [worktree]
        )
        let listed = HomeWorktree(worktree: worktree, rows: rows, untold: Activity())
        let shown = HomeProject(
            key: project.key,
            name: project.name,
            worktrees: [listed]
        )
        return Home(
            spaces: [HomeSpace(id: nil, name: nil, shown: true, projects: [shown])],
            hosts: [HomeHost(key: host.key, chatsHeard: true, terminalsHeard: true, loose: [])]
        )
    }

    /// The row of the tab at `place` of `layout`, holding `sessions`, as the core arranges it.
    private func row(_ place: Int, of layout: MacLayout, holding sessions: [Session]) -> HomeRow {
        let tab = layout.tabs[place]
        let grouped = tab.pages.allSatisfy { $0.group != nil }
        return .tab(
            HomeTab(
                mac: layout.mac,
                place: place,
                tabs: layout.tabs.count,
                tab: TabShape(layout: tab.layout, pages: tab.pages),
                sessions: sessions,
                group: grouped ? tab.pages.first?.group : nil
            )
        )
    }

    /// The rows of the worktree `key` names as the core arranges `layout` of it, the filter
    /// keeping `shown`.
    private func drawn(
        _ key: LayoutKey,
        laid layout: MacLayout,
        shown: Directory.Shown = .all
    ) -> [Directory.Row] {
        let sessions = sessions(on: key)
        let rows: [HomeRow] = [
            .session(
                sessions[0],
                toGroup: ToGroup(mac: layout.mac, pane: 3, terminal: "term_2")
            ),
            row(1, of: layout, holding: Array(sessions[1...2])),
            row(2, of: layout, holding: Array(sessions[3...6])),
            .session(sessions[7], toGroup: nil),
        ]
        let listed = home(key, rows: rows)
        let directory = Directory(home: listed, hosts: [macbook(key)], shown: shown)
        return directory.repos.flatMap(\.places).flatMap(\.rows)
    }

    /// The tab at `place` of `layout` of the worktree `key` names, as the core lists it on a row
    /// holding `sessions`.
    private func tab(
        _ place: Int,
        of layout: MacLayout,
        key: LayoutKey,
        holding sessions: [Session]
    ) throws -> Directory.Tab {
        guard case .tab(let listed) = row(place, of: layout, holding: sessions) else {
            throw Unread()
        }
        return try #require(Directory.Tab(listed, key: key, holding: sessions))
    }

    private func terminal(
        _ handle: String,
        on key: LayoutKey,
        status: TerminalStatus = .prompt,
        reason: String = "prompt"
    ) -> Session {
        let record = TerminalRecord(
            status: status,
            statusReason: reason,
            handle: handle,
            cwd: "/w/koyo"
        )
        let title = String(handle.dropFirst("term_".count))
        return .terminal(host: key.host, TerminalSummary(record: record, title: title))
    }

    private func chat(_ thread: String, on key: LayoutKey) -> Session {
        let summary = ThreadSummary(
            id: thread,
            cwd: "/w/koyo",
            title: thread,
            provider: .claude,
            unread: false,
            tabOpen: true,
            activity: Activity()
        )
        return .chat(host: key.host, summary)
    }

    /// The worktree's sessions in the order the Mac's tabs show them, and a terminal no tab shows
    /// after them.
    private func sessions(on key: LayoutKey) -> [Session] {
        [
            terminal("term_2", on: key), terminal("term_1", on: key), chat("thread-1", on: key),
            chat("thread-2", on: key), terminal("term_zsh", on: key),
            terminal("term_web", on: key), terminal("term_tests", on: key),
            terminal("term_9", on: key),
        ]
    }

    private func tabs(_ rows: [Directory.Row]) -> [Directory.Tab] {
        rows.compactMap { row in
            if case .tab(let tab) = row { tab } else { nil }
        }
    }

    @Test func eachRowIsDrawnAsTheCoreArrangedItATabsHoldingWhatTheFilterKeeps() throws {
        let (key, layout) = try followed()
        let sessions = sessions(on: key)
        let rows = drawn(key, laid: layout)
        #expect(rows.map(\.id) == [sessions[0], sessions[1], sessions[3], sessions[7]].map(\.id))
        #expect(
            tabs(rows).map { $0.sessions.map(\.id) } == [
                Array(sessions[1...2]).map(\.id), Array(sessions[3...6]).map(\.id),
            ]
        )
        #expect(tabs(rows).map(\.accessibilityID) == ["tab-1", "tab-5"])
        let split = try #require(tabs(rows).first)
        #expect(split.title(headed: sessions[2].id) == sessions[2].title, "a split, by its page")

        let chats = drawn(key, laid: layout, shown: .chats)
        #expect(chats.map(\.id) == [sessions[2], sessions[3]].map(\.id))
        #expect(
            tabs(chats).map { $0.sessions.map(\.id) } == [[sessions[2].id], [sessions[3].id]],
            "a tab's row holds what the filter keeps of it, and goes once it keeps none"
        )

        let grouped = try groupAlone(layout)
        let group = try tab(2, of: grouped, key: key, holding: Array(sessions[4...6]))
        #expect(group.isGroup && group.accessibilityID == "terminal-group-6")
        #expect(
            group.title(headed: sessions[5].id) == "Terminals",
            "a group alone is called as the Mac calls it, whichever terminal is shown"
        )
    }

    @Test func aTabsRowOpensItOnThePageShownLastElseTheMacsElseItsFirst() throws {
        let (key, layout) = try followed()
        let sessions = sessions(on: key)
        let opened = { (layout: MacLayout, shown: ShownPanes) throws -> (TabPage, SessionID) in
            let holding = layout.tabs[2].pages.count == 3 ? sessions[4...6] : sessions[3...6]
            let row = try self.tab(2, of: layout, key: key, holding: Array(holding))
            let tab = SessionTab(row.mac.opened(on: layout.tabs[2].shownOnTheMac))
            return (shown.page(of: tab), row.session(headed: tab.session(shown.pane(of: tab))).id)
        }
        var shown = ShownPanes()
        let chatShown = try opened(layout, shown)
        #expect(chatShown.0 == .pane(.pane(5)) && chatShown.1 == sessions[3].id)
        let macShown = try opened(besideGroup(layout, current: 1), shown)
        #expect(macShown.0 == .pane(.grouped(6, terminal: "term_zsh")))
        #expect(
            macShown.1 == sessions[4].id,
            "the row doesn't open the group's terminal the Mac shows"
        )
        #expect(try opened(besideGroup(layout, current: nil), shown).0 == .pane(.pane(5)))
        shown.show(.grouped(6, terminal: "term_tests"), of: .mac(key))
        let phoneShown = try opened(groupAlone(layout), shown)
        #expect(phoneShown.0 == .pane(.grouped(6, terminal: "term_tests")))
        #expect(phoneShown.1 == sessions[6].id)
    }

    @Test func closingATabAsksOfTheTerminalsItEndsAsTheMacAsks() throws {
        let (key, layout) = try followed()
        let records = { (sessions: [Session]) in
            { (handle: String) -> TerminalSummary? in
                sessions.lazy.compactMap { session -> TerminalSummary? in
                    guard case .terminal(_, let summary) = session,
                        summary.record.handle == handle
                    else { return nil }
                    return summary
                }.first
            }
        }
        let alone = try groupAlone(layout)
        let group = try tab(2, of: alone, key: key, holding: Array(sessions(on: key)[4...6])).mac
        let exited = ["term_zsh", "term_web", "term_tests"].map {
            terminal($0, on: key, status: .exited, reason: "")
        }
        #expect(Words.closeTerminals(group.ending(records(exited))) == nil)
        let atPrompt = Array(exited.dropLast()) + [terminal("term_tests", on: key)]
        #expect(
            Words.closeTerminals(group.ending(records(atPrompt)))?.question == "Close tests?",
            "a group's terminal at its prompt ends with the group unasked"
        )
        let mixed =
            [terminal("term_zsh", on: key, status: .running, reason: "")] + atPrompt.dropFirst()
        #expect(
            Words.closeTerminals(group.ending(records(mixed)))
                == Confirmation(
                    question: "Close 2 terminals?",
                    detail:
                        "zsh: running · tests: at the prompt, prompt. Closing ends what's running."
                )
        )
        let split = try tab(1, of: layout, key: key, holding: Array(sessions(on: key)[1...2])).mac
        #expect(split.ending(records([terminal("term_1", on: key)])).isEmpty)
        #expect(
            split.ending(records([terminal("term_1", on: key, status: .running, reason: "")]))
                .map(\.record.handle) == ["term_1"]
        )
        let running = [terminal("term_1", on: key, status: .running, reason: "")]
        let panes = split.layout.panes.map(\.pane)
        #expect(
            panes.map { split.ending(in: $0, records(running)).count }.sorted() == [0, 1],
            "a pane closed alone ends its own"
        )
    }

    @Test func aTerminalMovesOutOfItsGroupOrBackInItAndLandsOnItsPageThere() throws {
        let (key, layout) = try followed()
        let sessions = sessions(on: key)
        let beside = try tab(2, of: layout, key: key, holding: Array(sessions[3...6])).mac
        let move = { (page: TabPane, tab: MacTab) in tab.infos[page].flatMap(TerminalMove.init) }
        let out = try #require(move(.grouped(6, terminal: "term_web"), beside))
        #expect(
            out.act == .detach(pane: 6, terminal: "term_web") && out.words == Words.moveToNewTab
        )
        #expect(out.landed(at: PanePlace(pane: 9, tab: 3, worktree: key.worktree)) == .pane(9))
        #expect(move(.pane(5), beside) == nil, "a chat was offered a move")
        let split = try tab(1, of: layout, key: key, holding: Array(sessions[1...2])).mac
        let back = try #require(move(.pane(1), split))
        #expect(back.act == .attach(pane: 1) && back.words == Words.moveToTerminalGroup)
        #expect(
            back.landed(at: PanePlace(pane: 6, tab: 2, worktree: key.worktree))
                == .grouped(6, terminal: "term_1")
        )
        #expect(move(.pane(2), split) == nil, "a chat was offered a move")
    }

    /// Move to Terminal Group is offered on the row the core offered it on, a terminal the Mac
    /// shows alone in its tab, in a pane of its own, asking that Mac to put that pane back in the
    /// group; on no other.
    @Test func theMoveARowOffersIsTheOneTheCoreOffered() throws {
        let (key, layout) = try followed()
        let rows = drawn(key, laid: layout)
        let offered = { (session: SessionID) -> Directory.Moving? in
            rows.lazy.compactMap { row -> Directory.Moving? in
                guard case .session(let shown, let moving) = row, shown.id == session else {
                    return nil
                }
                return moving
            }.first
        }
        let alone = try #require(offered(terminal("term_2", on: key).id))
        #expect(alone.mac == layout.mac && alone.key == key && alone.move.act == .attach(pane: 3))
        #expect(alone.move.words == Words.moveToTerminalGroup)
        #expect(offered(terminal("term_9", on: key).id) == nil)
    }
}
