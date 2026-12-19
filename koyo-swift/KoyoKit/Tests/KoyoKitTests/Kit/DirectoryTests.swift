import Testing

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// The home's sessions by repository, then by worktree: each repository once on every host that
/// holds it, its worktrees with sessions in the project's order, each on its host, a chat in the
/// worktree its folder is in, a terminal in the one its host names; every host shown, or the one
/// picked; the filter and search narrowing them; a Mac's spaces paging them, its sidebar and its
/// tabs ordering them; and the repositories with sessions open, which a session's header lists.
struct DirectoryTests {
    private let macbook = Device(
        key: DeviceKey(hex: "02"),
        name: "koyo-macbook",
        address: "100.1.1.2:6278",
        build: Build(release: "1.0.0", commit: "c"),
        system: .macOS,
        state: .connected,
        services: [:]
    )
    private let buildbox = Device(
        key: DeviceKey(hex: "03"),
        name: "buildbox",
        address: "100.1.1.3:6278",
        build: Build(release: "1.0.0", commit: "c"),
        system: .linux,
        state: .offline,
        services: [:]
    )

    private var projects: [Project] {
        [
            Project(
                key: .remote("github.com/me/koyo"),
                name: "koyo",
                worktrees: [
                    worktree("km", on: macbook, at: "/w/koyo", branch: "main"),
                    worktree("ks", on: macbook, at: "/w/koyo-side", branch: "side"),
                    worktree("kb", on: buildbox, at: "/w/koyo", branch: "cl-w2-01"),
                ]
            ),
            Project(
                key: .minted("s"),
                name: "site",
                worktrees: [
                    worktree("sm", on: macbook, at: "/w/site", branch: "main")
                ]
            ),
        ]
    }

    private var threads: [DeviceKey: [ThreadSummary]] {
        [
            macbook.key: [
                chat("c1", in: "/w/koyo/src", titled: "Fix the login", unread: true),
                chat("c2", in: "/w/site", titled: "Closed", open: false),
                chat("c3", in: "/w/koyo-sidecar", titled: "Elsewhere"),
            ]
        ]
    }

    private var terminals: [DeviceKey: [TerminalSummary]] {
        [
            macbook.key: [
                terminal("t1", in: "/w/site"), terminal("t2", in: "/w/koyo"),
                terminal("t3", in: nil),
            ],
            buildbox.key: [terminal("t4", in: "/w/koyo")],
        ]
    }

    private func directory(
        host: DeviceKey? = nil,
        shown: Directory.Shown = .all,
        query: String = "",
        open: SessionID? = nil,
        order: Directory.Order = Directory.Order()
    ) -> Directory {
        Directory(
            hosts: [buildbox, macbook],
            projects: projects,
            threads: threads,
            terminals: terminals,
            host: host,
            shown: shown,
            query: query,
            open: open,
            order: order
        )
    }

    @Test func aRepositoryIsListedOnceWithItsWorktreesOnEveryHostEachOnItsHost() {
        let repos = directory().repos
        #expect(repos.map(\.name) == ["koyo", "site"])
        let koyo = repos[0]
        #expect(koyo.hosts.map(\.name) == ["buildbox", "koyo-macbook"])
        #expect(koyo.places.map(\.id) == ["km", "kb"])
        #expect(koyo.places.map(\.host.name) == ["koyo-macbook", "buildbox"])
        #expect(koyo.places[0].sessions.map(\.id) == [chatID("c1"), terminalID("t2")])
        #expect(
            koyo.places[1].sessions.map(\.id)
                == [.terminal(TerminalKey(host: buildbox.key, terminal: "t4"))]
        )
        #expect(repos[1].places.map(\.id) == ["sm"])
        #expect(repos[1].places[0].sessions.map(\.id) == [terminalID("t1")])
    }

    @Test func aWorktreeSaysAllThatGoesOnInItAndApartWhatNoSessionOfItSays() throws {
        let turn = Activity(work: Work(turn: true), attention: .unread)
        let watched = Activity(work: Work(beside: Beside(subagents: 2, tasks: 1)))
        let asks = Activity(attention: .needsYou)
        let place = try #require(
            Directory(
                hosts: [macbook],
                projects: projects,
                threads: [
                    macbook.key: [
                        chat("c1", in: "/w/koyo", titled: "At work", activity: turn),
                        chat("c2", in: "/w/koyo", titled: "Closed", open: false, activity: watched),
                    ]
                ],
                terminals: [macbook.key: [terminal("t1", in: "/w/koyo", activity: asks)]]
            ).repos.first?.places.first
        )
        #expect(place.sessions.map(\.activity) == [turn, asks])
        #expect(place.untold == watched)
        #expect(place.activity.work == Work(turn: true, beside: Beside(subagents: 2, tasks: 1)))
        #expect(place.activity.attention == .needsYou)
        #expect(Words.activity(place.activity) == "Needs input, Working, 2 subagents")
        #expect(
            Words.activity(Activity(work: Work(beside: Beside(tasks: 1))))
                == "Working in the background"
        )
        #expect(Words.activity(Activity()) == nil)
    }

    @Test func allHostsAreShownUntilOneIsPickedThenItsAloneWhileThePoolHasIt() {
        let alone = directory(host: buildbox.key).repos
        #expect(alone.map(\.name) == ["koyo"])
        #expect(alone[0].hosts == [buildbox])
        #expect(alone[0].places.map(\.id) == ["kb"])
        #expect(directory(host: macbook.key).repos.flatMap(\.places).map(\.id) == ["km", "sm"])
        let gone = directory(host: DeviceKey(hex: "09")).repos
        #expect(gone == directory().repos)
    }

    @Test func theSessionOpenIsListedWhateverNarrowsTheOthers() {
        func ids(_ directory: Directory) -> [SessionID] {
            directory.repos.flatMap(\.places).flatMap(\.sessions).map(\.id)
        }
        let far = SessionID.terminal(TerminalKey(host: buildbox.key, terminal: "t4"))
        #expect(
            ids(directory(shown: .terminals, open: chatID("c1")))
                == [chatID("c1"), terminalID("t2"), far, terminalID("t1")]
        )
        #expect(
            ids(directory(shown: .unread, open: terminalID("t1")))
                == [chatID("c1"), terminalID("t1")]
        )
        #expect(ids(directory(query: "nothing", open: chatID("c1"))) == [chatID("c1")])
        #expect(
            ids(directory(host: buildbox.key, open: terminalID("t1"))) == [far, terminalID("t1")]
        )
        #expect(directory(host: buildbox.key, open: nil) == directory(host: buildbox.key))
    }

    @Test func aMacsSpacesPageTheRepositoriesItsSidebarOrdersWorktreesAndItsTabsSessions() {
        let koyo = MacSpace.Placed(key: .remote("github.com/me/koyo"), worktrees: ["kb", "km"])
        let site = MacSpace.Placed(key: .minted("s"), worktrees: [])
        let sidebar = MacSidebar(
            spaces: [
                MacSpace(id: 4, name: "Web", projects: [site]),
                MacSpace(id: 2, name: "Core", projects: [koyo]),
                MacSpace(id: 7, name: "Empty", projects: []),
            ],
            shown: 2
        )
        let pane = { (id: UInt64, terminal: String?, chat: String?) in
            LayoutTab(
                index: Int(id),
                selected: false,
                layout: .pane(id),
                panes: [PaneInfo(pane: id, kind: .terminal, terminal: terminal, chat: chat)],
                current: id
            )
        }
        let tabs = MacLayout(mac: macbook.key, tabs: [pane(1, "t2", nil), pane(2, nil, "c1")])
        let orders = [LayoutKey(host: macbook.key, worktree: "km"): tabs.shows]
        let ordered = directory(order: Directory.Order(sidebar: sidebar, tabs: orders))
        #expect(ordered.pages.map(\.name) == ["Web", "Core", "Empty"])
        #expect(ordered.pages.map { $0.repos.map(\.name) } == [["site"], ["koyo"], []])
        #expect(ordered.page(swiped: nil)?.id == .space(2))
        #expect(ordered.repos[1].places.map(\.id) == ["kb", "km"])
        #expect(ordered.repos[1].places[1].sessions.map(\.id) == [terminalID("t2"), chatID("c1")])

        let partial = MacSidebar(
            spaces: [
                MacSpace(id: 1, name: "Side", projects: []),
                MacSpace(id: 2, name: "Core", projects: [koyo]),
            ],
            shown: 2
        )
        let homeless = directory(order: Directory.Order(sidebar: partial))
        #expect(homeless.pages.map { $0.repos.map(\.name) } == [[], ["koyo", "site"]])
        #expect(directory().pages.map(\.id) == [.every])
    }

    @Test func aWorktreeInCloudWithNoSessionIsListedApartWhileItsContainerIsMadeOrFailed() {
        let made = Project(
            key: .minted("c"),
            name: "cloud",
            worktrees: [
                worktree(
                    "cw",
                    on: buildbox,
                    at: "/w/cloud-a",
                    branch: "a",
                    container: .working,
                    said: "Installing"
                ),
                worktree(
                    "cf",
                    on: buildbox,
                    at: "/w/cloud-b",
                    branch: "b",
                    container: .failed,
                    said: "Couldn't install dependencies"
                ),
                worktree("cr", on: buildbox, at: "/w/cloud-c", branch: "c", container: .running),
            ]
        )
        let repos = Directory(
            hosts: [buildbox, macbook],
            projects: projects + [made],
            threads: threads,
            terminals: terminals
        ).repos
        let cloud = repos[2]
        #expect(cloud.places.isEmpty)
        #expect(cloud.making.map(\.id) == ["cw", "cf"])
        #expect(cloud.making.allSatisfy { $0.host == buildbox && $0.sessions.isEmpty })
        #expect(repos[0].making.isEmpty)
        let searched = Directory(
            hosts: [buildbox],
            projects: [made],
            threads: [:],
            terminals: [:],
            query: "a"
        )
        #expect(searched.repos[0].making.isEmpty)
    }

    @Test func theFilterKeepsOneKindOrWhatsUnreadAndSearchMatchesAnyOfItsWords() {
        let only = { (shown: Directory.Shown, query: String) in
            Directory(
                hosts: [buildbox, macbook],
                projects: projects,
                threads: threads,
                terminals: terminals,
                shown: shown,
                query: query
            )
            .repos.flatMap(\.places).flatMap(\.sessions).map(\.id)
        }
        let t4 = SessionID.terminal(TerminalKey(host: buildbox.key, terminal: "t4"))
        #expect(only(.terminals, "") == [terminalID("t2"), t4, terminalID("t1")])
        #expect(only(.chats, "") == [chatID("c1")])
        #expect(only(.unread, "") == [chatID("c1")])
        #expect(only(.all, "login") == [chatID("c1")])
        #expect(only(.all, "SITE") == [terminalID("t1")])
        #expect(only(.all, "macbook").count == 3)
        #expect(only(.all, "buildbox") == [t4])
        #expect(only(.all, "nothing").isEmpty)
    }

    @Test func aSessionsPlaceIsTheWorktreeItsListedInUnderItsRepository() {
        let found = directory().place(of: terminalID("t1"))
        #expect(found?.repo.name == "site")
        #expect(found?.place.host == macbook)
        #expect(found?.place.worktree.id == "sm")
        #expect(found?.session.title == "zsh")
        #expect(directory().place(of: terminalID("t3")) == nil)
        #expect(directory().sessions(in: projects[0].worktrees[0]).count == 2)
    }

    @Test func theHeaderListsTheRepositoriesWithSessionsOpen() {
        let lonely = Project(
            key: .minted("e"),
            name: "empty",
            worktrees: [worktree("em", on: macbook, at: "/w/empty", branch: "main")]
        )
        let paged = Directory(
            hosts: [buildbox, macbook],
            projects: [lonely] + projects,
            threads: threads,
            terminals: terminals
        )
        #expect(paged.repos.map(\.name) == ["empty", "koyo", "site"])
        #expect(paged.withSessions.map(\.name) == ["koyo", "site"])
    }

    private func worktree(
        _ id: String,
        on host: Device,
        at path: String,
        branch: String,
        container: Worktree.Container? = nil,
        said: String? = nil
    ) -> Worktree {
        Worktree(
            id: id,
            host: host.key,
            path: path,
            head: .branch(branch),
            main: false,
            container: container,
            said: said
        )
    }

    private func chat(
        _ id: String,
        in cwd: String,
        titled title: String,
        unread: Bool = false,
        open: Bool = true,
        activity: Activity = Activity()
    ) -> ThreadSummary {
        ThreadSummary(
            id: id,
            cwd: cwd,
            title: title,
            provider: .claude,
            unread: unread,
            tabOpen: open,
            activity: activity
        )
    }

    private func terminal(
        _ handle: String,
        in worktree: String?,
        activity: Activity = Activity()
    ) -> TerminalSummary {
        let record = TerminalRecord(
            status: .idle,
            statusReason: "prompt",
            handle: handle,
            worktree: worktree.map(TerminalRecord.Place.init(path:)),
            name: "zsh",
            title: nil,
            cwd: worktree ?? "/"
        )
        return TerminalSummary(record: record, preview: "", activity: activity)
    }

    private func chatID(_ id: String) -> SessionID {
        .chat(ChatKey(host: macbook.key, thread: id))
    }

    private func terminalID(_ handle: String) -> SessionID {
        .terminal(TerminalKey(host: macbook.key, terminal: handle))
    }
}
