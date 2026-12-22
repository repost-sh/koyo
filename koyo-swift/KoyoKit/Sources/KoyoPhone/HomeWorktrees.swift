import KoyoWire

/// The worktrees a home lists, by their ids, and the one each session it lists is in, as the core
/// put it there, which a session's screen finds its worktree by. It changes only as they do, not as
/// what goes on in a session does.
package struct HomeWorktrees: Equatable {
    private var worktrees: [String: Worktree] = [:]
    private var sessions: [SessionID: String] = [:]

    package init() {}

    /// The worktrees `home` lists, and the one each of its sessions is in.
    package init(_ home: Home) {
        for listed in home.worktrees {
            worktrees[listed.worktree.id] = listed.worktree
            for session in listed.rows.flatMap(\.sessions) {
                sessions[session.id] = listed.worktree.id
            }
        }
    }

    /// The worktree `id`; nil while the home lists none.
    package func worktree(id: String) -> Worktree? {
        worktrees[id]
    }

    /// The worktree `session` is in; nil while the home lists it in none.
    package func worktree(of session: SessionID) -> Worktree? {
        sessions[session].flatMap { worktrees[$0] }
    }
}
