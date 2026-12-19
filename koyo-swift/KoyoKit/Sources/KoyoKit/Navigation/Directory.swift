import Foundation
import KoyoPhone
import KoyoWire

/// The pool's sessions as the home lists them and a session's header lists their worktrees: by
/// repository, each project of the pool once, one repository on every host that holds it, as the
/// core keys a project (`Project.Key`); under it, its worktrees with a chat or a terminal open, on
/// the hosts shown, every host or the one picked, each with the host it's on; then the chats and
/// the terminals open in each. All of it in the order a Mac lists it (`MacSidebar`, `MacLayout`):
/// the repositories space by space (`pages`), each space's in its sidebar's order, a worktree's in
/// the sidebar's order of them, and its sessions in the order of the Mac's tabs and their panes;
/// what a Mac doesn't list comes after what it does, in the pool's order, and with no Mac's spaces
/// known the repositories are on one page, in the pool's order. A chat is in the worktree its
/// folder is in, a terminal in the worktree its host says. Narrowed to the sessions `shown` keeps
/// whose words hold `query`, and the one `open` on its screen, whatever they keep and whichever
/// host is picked, as its header is drawn from here. Apart, for the home, a repository's worktrees
/// in Cloud with no session open whose container is being made, or failed to be, as the Mac's rows
/// say them.
struct Directory: Equatable {
    /// A repository on the hosts shown: the project, the hosts of those that hold it, its
    /// worktrees with sessions open, and those in Cloud with none whose container is being made
    /// or failed to be.
    struct Repo: Identifiable, Equatable {
        let project: Project
        let hosts: [Device]
        let places: [Place]
        let making: [Place]

        var id: Project.Key { project.key }
        var name: String { project.name }
        /// What goes on in its worktrees, all of it.
        var activity: Activity { places.map(\.activity).together }
    }

    /// A worktree with sessions open, the project it's of, and the host it's on.
    struct Place: Identifiable, Equatable {
        let project: String
        let host: Device
        let worktree: Worktree
        let sessions: [Session]
        /// What goes on in its chats no tab shows, which no session of it says.
        let untold: Activity

        var id: String { worktree.id }
        /// What a person calls it: its branch, or its commit.
        var name: String { worktree.head.shown }
        /// What goes on in it, all of it.
        var activity: Activity { sessions.map(\.activity).together + untold }
    }

    /// Which sessions it lists.
    enum Shown: CaseIterable, Hashable, Sendable {
        case all, terminals, chats, unread

        func keeps(_ session: Session) -> Bool {
            switch (self, session) {
            case (.all, _), (.terminals, .terminal), (.chats, .chat): true
            case (.unread, _): session.unread
            case (.terminals, .chat), (.chats, .terminal): false
            }
        }
    }

    /// The pages the home's list swipes between: the Mac's spaces, or the one page.
    let pages: [Page]
    /// The repositories, page by page.
    var repos: [Repo] { pages.flatMap(\.repos) }
    /// The repositories with sessions open, which a session's header lists the worktrees of.
    var withSessions: [Repo] { repos.filter { !$0.places.isEmpty } }

    init(
        hosts: [Device],
        projects: [Project],
        threads: [DeviceKey: [ThreadSummary]],
        terminals: [DeviceKey: [TerminalSummary]],
        host picked: DeviceKey? = nil,
        shown: Shown = .all,
        query: String = "",
        open: SessionID? = nil,
        order: Order = Order()
    ) {
        let query = query.trimmingCharacters(in: .whitespaces)
        let byKey = Dictionary(hosts.map { ($0.key, $0) }) { first, _ in first }
        let hosts = Self.shown(hosts, picked: picked)
        let listed = Set(hosts.map(\.key))
        let found: [Repo] = projects.compactMap { project in
            let here = order.worktrees(of: project).compactMap { worktree in
                byKey[worktree.host].map { (worktree: worktree, host: $0) }
            }
            let places = here.compactMap { entry -> Place? in
                let (worktree, host) = entry
                let threads = (threads[host.key] ?? []).filter { worktree.holds($0.cwd) }
                let chats = threads.filter(\.tabOpen).map { Session.chat(host: host.key, $0) }
                let shells = (terminals[host.key] ?? [])
                    .filter { $0.record.worktree?.path == worktree.path }
                    .map { Session.terminal(host: host.key, $0) }
                let isListed = listed.contains(host.key)
                let words = [host.name, project.name, worktree.head.shown]
                let sessions = order.sessions(chats + shells, in: worktree).filter { session in
                    session.id == open
                        || isListed && shown.keeps(session)
                            && (query.isEmpty
                                || (words + [session.title, session.place]).contains {
                                    $0.localizedStandardContains(query)
                                })
                }
                return sessions.isEmpty
                    ? nil
                    : Place(
                        project: project.name,
                        host: host,
                        worktree: worktree,
                        sessions: sessions,
                        untold: threads.filter { !$0.tabOpen }.map(\.activity).together
                    )
            }
            let shownHere = here.filter { listed.contains($0.host.key) }
            guard !shownHere.isEmpty || !places.isEmpty else { return nil }
            let placed = Set(places.map(\.id))
            let making =
                query.isEmpty
                ? shownHere.filter {
                    $0.worktree.said != nil && !placed.contains($0.worktree.id)
                }.map {
                    Place(
                        project: project.name,
                        host: $0.host,
                        worktree: $0.worktree,
                        sessions: [],
                        untold: Activity()
                    )
                } : []
            return Repo(
                project: project,
                hosts: hosts.filter { host in here.contains { $0.host.key == host.key } },
                places: places,
                making: making
            )
        }
        pages = order.pages(of: found)
    }

    /// The pool's sessions as `phone` last heard them, on the host `picked`, or on every host, and
    /// the one `open` on its screen.
    @MainActor
    init(
        _ phone: Phone,
        host picked: DeviceKey? = nil,
        shown: Shown = .all,
        query: String = "",
        open: SessionID? = nil
    ) {
        self.init(
            hosts: phone.hosts,
            projects: phone.projects,
            threads: phone.threads,
            terminals: phone.terminalLists,
            host: picked,
            shown: shown,
            query: query,
            open: open,
            order: Order(sidebar: phone.sidebar(near: picked), tabs: phone.tabOrders)
        )
    }

    /// The pool's sessions as `phone` last heard them, on every host, in the pool's order: for
    /// what needs which sessions are open and where, not the order a Mac lists them in, so it
    /// doesn't follow the Macs' spaces and tabs.
    @MainActor
    init(unordered phone: Phone) {
        self.init(
            hosts: phone.hosts,
            projects: phone.projects,
            threads: phone.threads,
            terminals: phone.terminalLists
        )
    }

    /// The hosts of `hosts` shown with `picked` picked: that host while the pool has it, else
    /// every host.
    static func shown(_ hosts: [Device], picked: DeviceKey?) -> [Device] {
        let alone = hosts.filter { $0.key == picked }
        return alone.isEmpty ? hosts : alone
    }

    /// The sessions open in `worktree`, on its host.
    func sessions(in worktree: Worktree) -> [Session] {
        repos.lazy.flatMap(\.places).first { $0.id == worktree.id }?.sessions ?? []
    }

    /// A session where the directory lists it: in a worktree of a repository.
    struct Found {
        let repo: Repo
        let place: Place
        let session: Session
    }

    /// The worktree `session` is open in, with its repository; nil when it's in none listed.
    func place(of session: SessionID) -> Found? {
        for repo in repos {
            for place in repo.places {
                if let found = place.sessions.first(where: { $0.id == session }) {
                    return Found(repo: repo, place: place, session: found)
                }
            }
        }
        return nil
    }
}
