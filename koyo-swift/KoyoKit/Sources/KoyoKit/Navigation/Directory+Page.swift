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

    /// The page the list shows: the one `swiped` to while there's one, else the space the Mac
    /// shows.
    func page(swiped: Page.Key?) -> Page? {
        pages.first { $0.id == swiped } ?? pages.first(where: \.shown)
    }
}

extension Directory.Page {
    /// The page of `space`, the home's, holding `repos`.
    init(_ space: HomeSpace, repos: [Directory.Repo]) {
        self.init(
            id: space.id.map(Key.space) ?? .every,
            name: space.name,
            shown: space.shown,
            repos: repos
        )
    }
}
