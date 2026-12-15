import Testing

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// The home's sessions by host, then by worktree: each host once, its worktrees with sessions
/// in the projects' order, a chat in the worktree its folder is in, a terminal in the one its
/// host names, and the filter and search narrowing them; and the host and the page the switcher
/// shows of them.
struct DirectoryTests {
    private let macbook = Device(
        key: DeviceKey(hex: "02"),
        name: "koyo-macbook",
        address: "100.1.1.2:6278",
        build: Build(release: "1.0.0", commit: "c"),
        state: .connected,
        services: [:]
    )
    private let buildbox = Device(
        key: DeviceKey(hex: "03"),
        name: "buildbox",
        address: "100.1.1.3:6278",
        build: Build(release: "1.0.0", commit: "c"),
        state: .offline,
        services: [:]
    )

    private var projects: [Project] {
        [
            Project(
                key: .minted("k"),
                name: "koyo",
                worktrees: [
                    worktree("km", on: macbook, at: "/w/koyo", branch: "main"),
                    worktree("ks", on: macbook, at: "/w/koyo-side", branch: "side"),
                    worktree("kb", on: buildbox, at: "/w/koyo", branch: "fix"),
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
            buildbox.key: [],
        ]
    }

    @Test func hostsComeInThePoolsOrderEachWithItsWorktreesThatHoldSessions() {
        let directory = Directory(
            hosts: [buildbox, macbook],
            projects: projects,
            threads: threads,
            terminals: terminals
        )
        #expect(directory.hosts.map(\.device.name) == ["buildbox", "koyo-macbook"])
        #expect(directory.hosts[0].places.isEmpty)
        let places = directory.hosts[1].places
        #expect(places.map(\.name) == ["main", "main"])
        #expect(places.map(\.project) == ["koyo", "site"])
        #expect(places[0].sessions.map(\.id) == [chatID("c1"), terminalID("t2")])
        #expect(places[1].sessions.map(\.id) == [terminalID("t1")])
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
        let directory = Directory(
            hosts: [buildbox, macbook],
            projects: projects + [made],
            threads: threads,
            terminals: terminals
        )
        #expect(directory.hosts[0].places.isEmpty)
        #expect(directory.hosts[0].making.map(\.id) == ["cw", "cf"])
        #expect(
            directory.hosts[0].making.allSatisfy { $0.project == "cloud" && $0.sessions.isEmpty }
        )
        #expect(directory.hosts[1].making.isEmpty)
        let searched = Directory(
            hosts: [buildbox],
            projects: [made],
            threads: [:],
            terminals: [:],
            query: "a"
        )
        #expect(searched.hosts[0].making.isEmpty)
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
            .hosts.flatMap(\.places).flatMap(\.sessions).map(\.id)
        }
        #expect(only(.terminals, "") == [terminalID("t2"), terminalID("t1")])
        #expect(only(.chats, "") == [chatID("c1")])
        #expect(only(.unread, "") == [chatID("c1")])
        #expect(only(.all, "login") == [chatID("c1")])
        #expect(only(.all, "SITE") == [terminalID("t1")])
        #expect(only(.all, "macbook").count == 3)
        #expect(only(.all, "nothing").isEmpty)
    }

    @Test func aSessionsPlaceIsTheWorktreeItsListedIn() {
        let directory = Directory(
            hosts: [buildbox, macbook],
            projects: projects,
            threads: threads,
            terminals: terminals
        )
        let found = directory.place(of: terminalID("t1"))
        #expect(found?.host.device == macbook)
        #expect(found?.place.worktree.id == "sm")
        #expect(found?.session.title == "zsh")
        #expect(directory.place(of: terminalID("t3")) == nil)
    }

    @Test func theSwitcherShowsThePickedHostElseTheOneOfTheSessionShownLastElseOneWithSessions() {
        let directory = Directory(
            hosts: [buildbox, macbook],
            projects: projects,
            threads: threads,
            terminals: terminals
        )
        #expect(directory.shown(picked: buildbox.key, current: macbook.key)?.device == buildbox)
        #expect(directory.shown(picked: nil, current: macbook.key)?.device == macbook)
        #expect(directory.shown(picked: nil, current: nil)?.device == macbook)
        let empty = Directory(hosts: [buildbox], projects: projects, threads: [:], terminals: [:])
        #expect(empty.shown(picked: nil, current: nil)?.device == buildbox)
    }

    @Test func theSwitcherShowsThePageSwipedToElseTheWorktreeOfTheSessionShownLastElseTheFirst()
        throws
    {
        let directory = Directory(
            hosts: [buildbox, macbook],
            projects: projects,
            threads: threads,
            terminals: terminals
        )
        let host = try #require(directory.shown(picked: macbook.key, current: nil))
        #expect(host.page("sm", current: "km")?.id == "sm")
        #expect(host.page(nil, current: "sm")?.id == "sm")
        #expect(host.page(nil, current: nil)?.id == "km")
        #expect(host.page("gone", current: "gone")?.id == "km")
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
        open: Bool = true
    ) -> ThreadSummary {
        ThreadSummary(
            id: id,
            cwd: cwd,
            title: title,
            provider: .claude,
            status: .idle,
            unread: unread,
            tabOpen: open
        )
    }

    private func terminal(_ handle: String, in worktree: String?) -> TerminalSummary {
        let record = TerminalRecord(
            status: .idle,
            statusReason: "prompt",
            handle: handle,
            worktree: worktree.map(TerminalRecord.Place.init(path:)),
            name: "zsh",
            title: nil,
            cwd: worktree ?? "/"
        )
        return TerminalSummary(record: record, preview: "")
    }

    private func chatID(_ id: String) -> SessionID {
        .chat(ChatKey(host: macbook.key, thread: id))
    }

    private func terminalID(_ handle: String) -> SessionID {
        .terminal(TerminalKey(host: macbook.key, terminal: handle))
    }
}
