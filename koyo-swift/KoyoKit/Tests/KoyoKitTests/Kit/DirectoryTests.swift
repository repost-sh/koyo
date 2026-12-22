import Testing

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// The home as the core made it, drawn as it came and narrowed: its pages the Mac's spaces, each
/// repository's worktrees and sessions where the core put them; every host shown, or the one
/// picked; the filter and the search narrowing the sessions; the session open on its screen
/// listed whatever narrows the rest; and the repositories with sessions listed, which a session's
/// header lists.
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

    private var koyo: Project {
        Project(
            key: .remote("github.com/me/koyo"),
            name: "koyo",
            worktrees: [
                worktree("km", on: macbook, at: "/w/koyo", branch: "main"),
                worktree("ks", on: macbook, at: "/w/koyo-side", branch: "side"),
                worktree("kb", on: buildbox, at: "/w/koyo", branch: "cl-w2-01"),
            ]
        )
    }

    private var site: Project {
        Project(
            key: .minted("s"),
            name: "site",
            worktrees: [worktree("sm", on: macbook, at: "/w/site", branch: "main")]
        )
    }

    /// The pool's two projects as the core lists them with what's open in each: the chat `c1`
    /// and the terminal `t2` in `km`, `t4` in `kb` and `t1` in `sm`, its closed chat untold.
    private var projects: [HomeProject] {
        [
            listed(
                koyo,
                [
                    "km": [chat("c1", titled: "Fix the login", unread: true), terminal("t2")],
                    "kb": [terminal("t4", on: buildbox)],
                ]
            ),
            listed(site, ["sm": [terminal("t1")]]),
        ]
    }

    /// The home of `projects` in the one space of every project.
    private func home(_ projects: [HomeProject]? = nil) -> Home {
        Home(
            spaces: [
                HomeSpace(id: nil, name: nil, shown: true, projects: projects ?? self.projects)
            ],
            hosts: [macbook, buildbox].map {
                HomeHost(key: $0.key, chatsHeard: true, terminalsHeard: true, loose: [])
            }
        )
    }

    private func directory(
        _ home: Home? = nil,
        host: DeviceKey? = nil,
        shown: Directory.Shown = .all,
        open: SessionID? = nil
    ) -> Directory {
        let listed = home ?? self.home()
        return Directory(
            home: Home(picked: host, spaces: listed.spaces, hosts: listed.hosts),
            hosts: [buildbox, macbook],
            shown: shown,
            open: open
        )
    }

    @Test func aRepositoryIsListedWithItsWorktreesAndSessionsWhereTheCorePutThem() {
        let repos = directory().repos
        #expect(repos.map(\.name) == ["koyo", "site"])
        let koyo = repos[0]
        #expect(koyo.hosts.map(\.name) == ["buildbox", "koyo-macbook"], "by name")
        #expect(koyo.places.map(\.id) == ["km", "ks", "kb"], "one with none open too")
        #expect(koyo.places.map(\.host.name) == ["koyo-macbook", "koyo-macbook", "buildbox"])
        #expect(koyo.places[1].rows.isEmpty)
        #expect(koyo.places[0].sessions.map(\.id) == [chatID("c1"), terminalID("t2")])
        #expect(
            koyo.places[2].sessions.map(\.id)
                == [.terminal(TerminalKey(host: buildbox.key, terminal: "t4"))]
        )
        #expect(repos[1].places.map(\.id) == ["sm"])
        #expect(repos[1].places[0].sessions.map(\.id) == [terminalID("t1")])
    }

    @Test func aWorktreeSaysAllThatGoesOnInItAndApartWhatNoSessionOfItSays() throws {
        let turn = Activity(work: Work(turn: true), attention: .unread)
        let watched = Activity(work: Work(beside: Beside(subagents: 2, tasks: 1)))
        let asks = Activity(attention: .needsYou)
        let open = [chat("c1", titled: "At work", activity: turn), terminal("t1", activity: asks)]
        let busy = listed(koyo, ["km": open], untold: watched)
        let place = try #require(directory(home([busy])).repos.first?.places.first)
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
        #expect(
            directory(host: macbook.key).repos.flatMap(\.places).map(\.id) == ["km", "ks", "sm"]
        )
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
        #expect(
            ids(directory(host: buildbox.key, open: terminalID("t1"))) == [far, terminalID("t1")]
        )
        #expect(directory(host: buildbox.key, open: nil) == directory(host: buildbox.key))
    }

    @Test func theMacsSpacesAreThePagesTheSpaceItShowsTheOneShownWithNoHomeTheOnePageOfNone() {
        let spaces = Home(
            spaces: [
                HomeSpace(id: 4, name: "Web", shown: false, projects: [projects[1]]),
                HomeSpace(id: 2, name: "Core", shown: true, projects: [projects[0]]),
                HomeSpace(id: 7, name: "Empty", shown: false, projects: []),
            ],
            hosts: []
        )
        let paged = directory(spaces)
        #expect(paged.pages.map(\.name) == ["Web", "Core", "Empty"])
        #expect(paged.pages.map(\.id) == [.space(4), .space(2), .space(7)])
        #expect(paged.pages.map { $0.repos.map(\.name) } == [["site"], ["koyo"], []])
        #expect(paged.page(swiped: nil)?.id == .space(2), "the space the Mac shows")
        #expect(paged.page(swiped: .space(7))?.id == .space(7))
        #expect(directory().pages.map(\.id) == [.every])
        let none = Directory(home: nil, hosts: [buildbox, macbook])
        #expect(none.pages.map(\.id) == [.every] && none.repos.isEmpty)
    }

    @Test func aWorktreeInCloudIsListedAsItsContainerIsMadeOrFailed() {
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
        let repos = directory(home(projects + [listed(made, [:])])).repos
        let cloud = repos[2]
        #expect(cloud.places.map(\.id) == ["cw", "cf", "cr"])
        #expect(
            cloud.places.map(\.worktree.said) == [
                "Installing", "Couldn't install dependencies", nil,
            ]
        )
    }

    @Test func theFilterKeepsOneKindOrWhatsUnread() {
        let only = { (shown: Directory.Shown) in
            directory(shown: shown).repos.flatMap(\.places).flatMap(\.sessions).map(\.id)
        }
        let t4 = SessionID.terminal(TerminalKey(host: buildbox.key, terminal: "t4"))
        #expect(only(.terminals) == [terminalID("t2"), t4, terminalID("t1")])
        #expect(only(.chats) == [chatID("c1")])
        #expect(only(.unread) == [chatID("c1")])
        let kept = directory(shown: .chats).repos
        #expect(kept.map { $0.places.map(\.id) } == [["km"], []], "only worktrees with some")
    }

    @Test func aWorktreesSessionsAreThoseListedInIt() {
        #expect(directory().sessions(in: koyo.worktrees[0]).count == 2)
    }

    @Test func eachHostIsAsThePoolsStateHasItNowAndAWorktreeOnAHostItLacksIsntListed() {
        let reconnecting = Device(
            key: buildbox.key,
            name: "buildbox",
            address: buildbox.address,
            build: buildbox.build,
            system: .linux,
            state: .reconnecting,
            services: [:]
        )
        let now = Directory(home: home(), hosts: [reconnecting, macbook])
        #expect(now.repos[0].places[2].host.state == .reconnecting, "the pool's state now")
        #expect(now.repos[0].hosts.map(\.state) == [.reconnecting, .connected])
        let lacking = Directory(home: home(), hosts: [macbook])
        #expect(lacking.repos[0].places.map(\.id) == ["km", "ks"], "buildbox left the pool")
    }

    @Test func theHeaderListsTheRepositoriesWithSessionsListed() {
        let lonely = Project(
            key: .minted("e"),
            name: "empty",
            worktrees: [worktree("em", on: macbook, at: "/w/empty", branch: "main")]
        )
        let paged = directory(home([listed(lonely, [:])] + projects))
        #expect(paged.repos.map(\.name) == ["empty", "koyo", "site"])
        #expect(paged.withSessions.map(\.name) == ["koyo", "site"])
        #expect(paged.withSessions[0].places.map(\.id) == ["km", "kb"])
    }

    /// `project` as the core lists it, each of its worktrees with the sessions `open` says, each
    /// on a row of its own, what goes on in its chats no tab shows `untold`.
    private func listed(
        _ project: Project,
        _ open: [String: [Session]],
        untold: Activity = Activity()
    ) -> HomeProject {
        let worktrees = project.worktrees.map { worktree in
            HomeWorktree(
                worktree: worktree,
                rows: (open[worktree.id] ?? []).map { .session($0, toGroup: nil) },
                untold: untold
            )
        }
        return HomeProject(key: project.key, name: project.name, worktrees: worktrees)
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
        titled title: String,
        unread: Bool = false,
        activity: Activity = Activity()
    ) -> Session {
        .chat(
            host: macbook.key,
            ThreadSummary(
                id: id,
                cwd: "/w/koyo",
                title: title,
                provider: .claude,
                unread: unread,
                tabOpen: true,
                activity: activity
            )
        )
    }

    private func terminal(
        _ handle: String,
        on host: Device? = nil,
        activity: Activity = Activity()
    ) -> Session {
        let record = TerminalRecord(
            status: .prompt,
            statusReason: "prompt",
            handle: handle,
            cwd: "/w/koyo"
        )
        return .terminal(
            host: (host ?? macbook).key,
            TerminalSummary(record: record, title: "zsh", activity: activity)
        )
    }

    private func chatID(_ id: String) -> SessionID {
        .chat(ChatKey(host: macbook.key, thread: id))
    }

    private func terminalID(_ handle: String) -> SessionID {
        .terminal(TerminalKey(host: macbook.key, terminal: handle))
    }
}
