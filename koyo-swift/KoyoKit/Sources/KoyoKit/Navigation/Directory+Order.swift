import KoyoPhone
import KoyoWire

extension Directory {
    /// A page of the home's list: a space of the Mac's sidebar, its name, whether the Mac shows
    /// it, and its repositories in the order the Mac lists them; with no Mac's spaces known, the
    /// one page of every repository, which has no name.
    struct Page: Identifiable, Equatable {
        /// Which page it is: a Mac's space, by its id, or the one of every repository.
        enum Key: Hashable, Sendable {
            case space(UInt64)
            case every
        }

        let id: Key
        let name: String?
        let shown: Bool
        let repos: [Repo]

        /// What goes on in its repositories, all of it, as its mark says it.
        var activity: Activity { repos.map(\.activity).together }
    }

    /// The order a Mac lists things in, which the directory takes: the spaces of its sidebar, and
    /// what the Mac's tabs of each worktree followed show, in order (`Phone.tabOrders`). With
    /// neither, the pool's order.
    struct Order {
        var sidebar: MacSidebar?
        var tabs: [LayoutKey: [PaneWith]] = [:]

        /// The pages of `repos`: each of the Mac's spaces with its repositories, in its order,
        /// and those no space holds last in the space the Mac shows, as the Mac takes in a project
        /// none holds; with no Mac's spaces, the one page of them all.
        func pages(of repos: [Repo]) -> [Page] {
            guard let sidebar, !sidebar.spaces.isEmpty else {
                return [Page(id: .every, name: nil, shown: true, repos: repos)]
            }
            let byKey = Dictionary(repos.map { ($0.id, $0) }) { first, _ in first }
            let held = Set(sidebar.spaces.flatMap(\.projects).map(\.key))
            let homeless = repos.filter { !held.contains($0.id) }
            let shown = sidebar.spaces.first { $0.id == sidebar.shown } ?? sidebar.spaces[0]
            return sidebar.spaces.map { space in
                let listed = space.projects.compactMap { byKey[$0.key] }
                let isShown = space.id == shown.id
                return Page(
                    id: .space(space.id),
                    name: space.name,
                    shown: isShown,
                    repos: isShown ? listed + homeless : listed
                )
            }
        }

        /// `project`'s worktrees in the order the Mac's sidebar lists them, those it doesn't
        /// after, in the pool's order.
        func worktrees(of project: Project) -> [Worktree] {
            let placed = sidebar?.spaces.lazy.flatMap(\.projects).first { $0.key == project.key }
            guard let order = placed?.worktrees else { return project.worktrees }
            return Self.ordered(project.worktrees, by: order, \.id)
        }

        /// `sessions`, open in `worktree`, in the order of the Mac's tabs, and of each tab's panes,
        /// that show them; those no tab shows after, in the order given.
        func sessions(_ sessions: [Session], in worktree: Worktree) -> [Session] {
            let key = LayoutKey(host: worktree.host, worktree: worktree.id)
            guard let order = tabs[key] else { return sessions }
            return Self.ordered(sessions, by: order, \.id.shown)
        }

        /// `items` with those whose `name` is in `order` first, in its order, and the rest after,
        /// as they were.
        private static func ordered<Item, Name: Hashable>(
            _ items: [Item],
            by order: [Name],
            _ name: (Item) -> Name
        ) -> [Item] {
            let rank = Dictionary(order.enumerated().map { ($1, $0) }) { first, _ in first }
            let ranked = items.compactMap { item in rank[name(item)].map { (rank: $0, item: item) }
            }
            let rest = items.filter { rank[name($0)] == nil }
            return ranked.sorted { $0.rank < $1.rank }.map(\.item) + rest
        }
    }

    /// The page the list shows: the one `swiped` to while there's one, else the space the Mac
    /// shows.
    func page(swiped: Page.Key?) -> Page? {
        pages.first { $0.id == swiped } ?? pages.first(where: \.shown)
    }
}

extension SessionID {
    /// What a pane of a Mac's tab that shows it shows: its terminal, or its chat.
    var shown: PaneWith {
        switch self {
        case .terminal(let key): .terminal(key.terminal)
        case .chat(let key): .chat(key.thread)
        }
    }
}
