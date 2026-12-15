import KoyoWire

extension Directory {
    /// The repositories the overview pages: those with sessions open.
    var paged: [Repo] {
        repos.filter { !$0.places.isEmpty }
    }

    /// The page the overview shows: the repository swiped to, else that of the session shown
    /// last, else the first.
    func page(_ swiped: Project.Key?, current: Project.Key?) -> Repo? {
        let paged = paged
        return paged.first { $0.id == swiped } ?? paged.first { $0.id == current } ?? paged.first
    }
}
