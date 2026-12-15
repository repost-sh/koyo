/// How the home shows the sessions: as a list, rows on a card under each worktree, or as the
/// overview of the zoom space, live cards under each worktree, a page a repository, the eye
/// switching between them in place.
enum HomeDisplay: String, Sendable {
    case list, overview
}
