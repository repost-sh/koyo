import Foundation
import KoyoPhone
import KoyoWire

/// The pool's sessions as the home lists them and the switcher pages them: by host, each host
/// of the pool once, in the pool's order; then by worktree, those of the host that have a chat
/// or a terminal open, in the order of the projects and of their worktrees; then the chats and
/// the terminals open in each, as their hosts list them. A chat is in the worktree its folder is
/// in, a terminal in the worktree its host says. Narrowed to the sessions `shown` keeps whose
/// words hold `query`. Apart, for the home, a host's worktrees in Cloud with no session open whose
/// container is being made, or failed to be, as the Mac's rows say them.
struct Directory: Equatable {
    /// A host, its worktrees with sessions open, none when it has none, and those of its
    /// worktrees in Cloud with none whose container is being made or failed to be.
    struct Host: Identifiable, Equatable {
        let device: Device
        let places: [Place]
        let making: [Place]

        var id: DeviceKey { device.key }
    }

    /// A worktree with sessions open, and the project it's of.
    struct Place: Identifiable, Equatable {
        let project: String
        let worktree: Worktree
        let sessions: [Session]

        var id: String { worktree.id }
        /// What a person calls it: its branch, or its commit.
        var name: String { worktree.head.shown }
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

    let hosts: [Host]

    init(
        hosts: [Device],
        projects: [Project],
        threads: [DeviceKey: [ThreadSummary]],
        terminals: [DeviceKey: [TerminalSummary]],
        shown: Shown = .all,
        query: String = ""
    ) {
        let query = query.trimmingCharacters(in: .whitespaces)
        self.hosts = hosts.map { device in
            let places = projects.flatMap { project in
                project.worktrees.filter { $0.host == device.key }.compactMap {
                    worktree -> Place? in
                    let chats = (threads[device.key] ?? [])
                        .filter { $0.tabOpen && worktree.holds($0.cwd) }
                        .map { Session.chat(host: device.key, $0) }
                    let shells = (terminals[device.key] ?? [])
                        .filter { $0.record.worktree?.path == worktree.path }
                        .map { Session.terminal(host: device.key, $0) }
                    let words = [device.name, project.name, worktree.head.shown]
                    let sessions = (chats + shells).filter { session in
                        shown.keeps(session)
                            && (query.isEmpty
                                || (words + [session.title, session.place]).contains {
                                    $0.localizedStandardContains(query)
                                })
                    }
                    return sessions.isEmpty
                        ? nil : Place(project: project.name, worktree: worktree, sessions: sessions)
                }
            }
            let open = Set(places.map(\.id))
            let making =
                query.isEmpty
                ? projects.flatMap { project in
                    project.worktrees
                        .filter { $0.host == device.key && $0.said != nil && !open.contains($0.id) }
                        .map { Place(project: project.name, worktree: $0, sessions: []) }
                } : []
            return Host(device: device, places: places, making: making)
        }
    }

    /// The pool's sessions as `phone` last heard them.
    @MainActor
    init(_ phone: Phone, shown: Shown = .all, query: String = "") {
        self.init(
            hosts: phone.hosts,
            projects: phone.projects,
            threads: phone.threads,
            terminals: phone.terminalLists,
            shown: shown,
            query: query
        )
    }

    /// The sessions open in `worktree`, on its host.
    func sessions(in worktree: Worktree) -> [Session] {
        hosts.first { $0.id == worktree.host }?.places.first { $0.id == worktree.id }?.sessions
            ?? []
    }

    /// A session where the directory lists it: in a worktree of a host.
    struct Found {
        let host: Host
        let place: Place
        let session: Session
    }

    /// The worktree `session` is open in, with its host; nil when it's in none listed.
    func place(of session: SessionID) -> Found? {
        for host in hosts {
            for place in host.places {
                if let found = place.sessions.first(where: { $0.id == session }) {
                    return Found(host: host, place: place, session: found)
                }
            }
        }
        return nil
    }
}
