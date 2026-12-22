import Foundation

/// The home as the core makes it (`koyo_phone::Home`), one tree of all it follows, which the app
/// draws as it comes: the host the person picked, which it's listed for, or every host; the
/// spaces of a Mac's sidebar, each with its projects in the sidebar's order; each project with its
/// worktrees in the sidebar's order; each worktree with its rows as the Mac's sidebar lists its
/// tabs; each row with its sessions; and each host of the home, by its key, with its sessions in
/// none of its worktrees. How each host stands is the pool's state.
package struct Home: Decodable, Hashable, Sendable {
    package let picked: DeviceKey?
    package let spaces: [HomeSpace]
    package let hosts: [HomeHost]

    package init(picked: DeviceKey? = nil, spaces: [HomeSpace], hosts: [HomeHost]) {
        self.picked = picked
        self.spaces = spaces
        self.hosts = hosts
    }
}

/// A host of the home, by its key: whether the home holds what it answered of its chats and of its
/// terminals, which it doesn't while the host never answered, when what it has of them isn't
/// known; and its sessions open in none of the home's worktrees, which no row lists, a chat a tab
/// shows working in no worktree, a terminal of none.
package struct HomeHost: Decodable, Hashable, Sendable {
    package let key: DeviceKey
    package let chatsHeard: Bool
    package let terminalsHeard: Bool
    package let loose: [Session]

    private enum CodingKeys: String, CodingKey {
        case key, loose
        case chatsHeard = "chats_heard"
        case terminalsHeard = "terminals_heard"
    }

    package init(key: DeviceKey, chatsHeard: Bool, terminalsHeard: Bool, loose: [Session]) {
        self.key = key
        self.chatsHeard = chatsHeard
        self.terminalsHeard = terminalsHeard
        self.loose = loose
    }
}

/// A space of the home: one of a Mac's sidebar, by its id and its name, whether the Mac shows it,
/// and its projects in the order its sidebar lists them; with no Mac's spaces known, the one space
/// of every project, which has neither id nor name.
package struct HomeSpace: Decodable, Hashable, Sendable {
    package let id: UInt64?
    package let name: String?
    package let shown: Bool
    package let projects: [HomeProject]

    package init(id: UInt64?, name: String?, shown: Bool, projects: [HomeProject]) {
        self.id = id
        self.name = name
        self.shown = shown
        self.projects = projects
    }
}

/// A project of the home: its key and its name; and its worktrees, every one the pool lists on a
/// host of the pool, which a session or a worktree is made in, in the order the Mac's sidebar lists
/// them, each with its rows.
package struct HomeProject: Decodable, Hashable, Sendable {
    package let key: Project.Key
    package let name: String
    package let worktrees: [HomeWorktree]

    package init(key: Project.Key, name: String, worktrees: [HomeWorktree]) {
        self.key = key
        self.name = name
        self.worktrees = worktrees
    }

    /// The project it lists, with its worktrees.
    package var project: Project {
        Project(key: key, name: name, worktrees: worktrees.map(\.worktree))
    }
}

/// A worktree of the home: the worktree, on the host it's current on, its rows, and what goes on
/// in its chats no tab shows, which no row says.
package struct HomeWorktree: Decodable, Hashable, Sendable {
    package let worktree: Worktree
    package let rows: [HomeRow]
    package let untold: Activity

    package init(worktree: Worktree, rows: [HomeRow], untold: Activity) {
        self.worktree = worktree
        self.rows = rows
        self.untold = untold
    }
}

/// A row of a worktree's card: a tab of the Mac's layout of it with several pages or a terminal
/// group; or a session on a row of its own, with the move back in the worktree's terminal group
/// its menu offers of a terminal a Mac shows alone in its tab, in a pane of its own.
package enum HomeRow: Decodable, Hashable, Sendable {
    case tab(HomeTab)
    case session(Session, toGroup: ToGroup?)

    private struct Alone: Decodable {
        let session: Session
        let toGroup: ToGroup?

        private enum CodingKeys: String, CodingKey {
            case session
            case toGroup = "to_group"
        }
    }

    package init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        switch tagged.name {
        case "tab": self = .tab(try tagged.value())
        case "session":
            let fields = try tagged.value(Alone.self)
            self = .session(fields.session, toGroup: fields.toGroup)
        default: throw tagged.unknown("row")
        }
    }

    /// The sessions it holds, in its order.
    package var sessions: [Session] {
        switch self {
        case .tab(let tab): tab.sessions
        case .session(let session, _): [session]
        }
    }
}

/// A tab of a Mac's layout on a row of its own: the Mac, its place among the worktree's tabs and
/// how many there are, the tab as the home draws it, the sessions it shows in its order, and of a
/// terminal group alone, the group's title, which the Mac's sidebar names it by. Which of its
/// pages the Mac shows is the worktree's layout's.
package struct HomeTab: Decodable, Hashable, Sendable {
    package let mac: DeviceKey
    package let place: Int
    package let tabs: Int
    package let tab: TabShape
    package let sessions: [Session]
    package let group: String?

    package init(
        mac: DeviceKey,
        place: Int,
        tabs: Int,
        tab: TabShape,
        sessions: [Session],
        group: String?
    ) {
        self.mac = mac
        self.place = place
        self.tabs = tabs
        self.tab = tab
        self.sessions = sessions
        self.group = group
    }
}

/// A tab of a Mac's layout as the home draws it: its pane tree, and its pages, as the layout has
/// them (`LayoutTab`), each with what it shows; what changes as a page is used left out, the page
/// the person at the Mac is in and the pages' titles among them.
package struct TabShape: Decodable, Hashable, Sendable {
    package let layout: PaneTree
    package let pages: [PaneInfo]

    package init(layout: PaneTree, pages: [PaneInfo]) {
        self.layout = layout
        self.pages = pages
    }
}

/// The move a row offers of a terminal a Mac shows alone in its tab, in a pane of its own: back in
/// its worktree's terminal group. The Mac it's asked of, the pane, and the terminal's handle.
package struct ToGroup: Decodable, Hashable, Sendable {
    package let mac: DeviceKey
    package let pane: UInt64
    package let terminal: String

    package init(mac: DeviceKey, pane: UInt64, terminal: String) {
        self.mac = mac
        self.pane = pane
        self.terminal = terminal
    }
}

extension Home {
    /// Each worktree of it, space by space, each once: a project a Mac lists in two spaces is in
    /// both.
    package var worktrees: [HomeWorktree] {
        var seen = Set<String>()
        return spaces.flatMap(\.projects).flatMap(\.worktrees).filter {
            seen.insert($0.worktree.id).inserted
        }
    }

    /// Each session of it, row by row, each once, then each host's in none of its worktrees.
    package var sessions: [Session] {
        worktrees.flatMap(\.rows).flatMap(\.sessions) + hosts.flatMap(\.loose)
    }
}
