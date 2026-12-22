import Foundation
import KoyoPhone
import KoyoWire

/// The home as the core made it (`Home`), as the home's list and a session's header show it: its
/// pages, the spaces of the Mac's sidebar or the one page of every repository, each repository and
/// worktree where the core put it, and each worktree's rows as the core arranged them, on the
/// hosts shown, every host or the one the home was listed for as the person picked it. Every
/// worktree is listed, one with nothing open too, as the Mac's sidebar lists it; while `shown`
/// keeps one kind of session, only the sessions it keeps, and the worktrees that have any. The
/// session `open` on its screen is listed whatever they keep and whichever host is picked, as its
/// header is drawn from here. A host picked narrows the list once the core's home listed for it
/// comes, never the home listed before. Each host is as the pool's state has it now, which the
/// home names by its key; a worktree on a host the pool no longer has isn't listed. A repository
/// is listed while it has a worktree on a host shown, or sessions listed. With no home yet, the
/// one page of no repository.
struct Directory: Equatable {
    /// A repository on the hosts shown: the project, the hosts shown that hold it, by name, and its
    /// worktrees listed.
    struct Repo: Identifiable, Equatable {
        let project: Project
        let hosts: [Device]
        let places: [Place]

        var id: Project.Key { project.key }
        var name: String { project.name }
        /// What goes on in its worktrees, all of it.
        var activity: Activity { places.map(\.activity).together }
    }

    /// A worktree listed: the project it's of, the host it's on, its rows as the core arranged
    /// them, narrowed, none with nothing open there, and what goes on in its chats no tab shows.
    struct Place: Identifiable, Equatable {
        let project: String
        let host: Device
        let worktree: Worktree
        let rows: [Row]
        /// What goes on in its chats no tab shows, which no session of it says.
        let untold: Activity

        var id: String { worktree.id }
        /// What a person calls it: its branch, or its commit.
        var name: String { worktree.head.shown }
        /// Its sessions listed, row by row.
        var sessions: [Session] { rows.flatMap(\.sessions) }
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
    /// The repositories with sessions listed, each with its worktrees that have some, which a
    /// session's header lists.
    var withSessions: [Repo] {
        repos.compactMap { repo in
            let places = repo.places.filter { !$0.rows.isEmpty }
            guard !places.isEmpty else { return nil }
            return Repo(project: repo.project, hosts: repo.hosts, places: places)
        }
    }

    init(
        home: Home?,
        hosts: [Device],
        shown: Shown = .all,
        open: SessionID? = nil
    ) {
        guard let home else {
            pages = [Page(id: .every, name: nil, shown: true, repos: [])]
            return
        }
        let narrowing = Narrowing(
            devices: Dictionary(hosts.map { ($0.key, $0) }) { first, _ in first },
            hosts: Set(Self.shown(hosts, picked: home.picked).map(\.key)),
            shown: shown,
            open: open
        )
        pages = home.spaces.map { space in
            Page(space, repos: space.projects.compactMap { narrowing.repo($0) })
        }
    }

    /// The home as `phone` last heard it, and the session `open` on its screen.
    @MainActor
    init(
        _ phone: Phone,
        shown: Shown = .all,
        open: SessionID? = nil
    ) {
        self.init(
            home: phone.home,
            hosts: phone.hosts,
            shown: shown,
            open: open
        )
    }

    /// The hosts of `hosts` shown with `picked` picked: that host while the pool has it, else
    /// every host.
    static func shown(_ hosts: [Device], picked: DeviceKey?) -> [Device] {
        let alone = hosts.filter { $0.key == picked }
        return alone.isEmpty ? hosts : alone
    }

    /// The sessions listed in `worktree`, on its host.
    func sessions(in worktree: Worktree) -> [Session] {
        repos.lazy.flatMap(\.places).first { $0.id == worktree.id }?.sessions ?? []
    }
}

/// What narrows the home's sessions: the pool's hosts as they are now, by their keys; the hosts
/// shown, the kind kept, and the session open on its screen, which is
/// listed whatever narrows the rest.
private struct Narrowing {
    let devices: [DeviceKey: Device]
    let hosts: Set<DeviceKey>
    let shown: Directory.Shown
    let open: SessionID?

    /// `listed` narrowed: nil while it has no worktree on a host shown and none listed.
    func repo(_ listed: HomeProject) -> Directory.Repo? {
        let places = listed.worktrees.compactMap { place($0, of: listed.name) }
        let here = Set(listed.worktrees.map(\.worktree.host)).intersection(hosts)
        guard !here.isEmpty || !places.isEmpty else { return nil }
        return Directory.Repo(
            project: listed.project,
            hosts: here.compactMap { devices[$0] }.sorted(by: Device.byName),
            places: places
        )
    }

    /// `worktree`, of the project called `project`, narrowed: nil on a host not shown, or while one
    /// kind of session is kept, when none of its sessions is listed, and while the pool hasn't
    /// its host.
    private func place(_ worktree: HomeWorktree, of project: String) -> Directory.Place? {
        guard let host = devices[worktree.worktree.host] else { return nil }
        let key = LayoutKey(host: worktree.worktree.host, worktree: worktree.worktree.id)
        let listed = hosts.contains(worktree.worktree.host)
        let keeps = { (session: Session) in
            session.id == open || listed && shown.keeps(session)
        }
        let rows = worktree.rows.compactMap { Directory.Row($0, key: key, keeping: keeps) }
        guard !rows.isEmpty || listed && shown == .all else { return nil }
        return Directory.Place(
            project: project,
            host: host,
            worktree: worktree.worktree,
            rows: rows,
            untold: worktree.untold
        )
    }
}
