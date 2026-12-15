import CoreGraphics

/// Where the zoom space stands at rest, from up close out: a session's page; its repository's
/// overview, every worktree of it a section of cards; and the deck of every repository. A pinch
/// closed far enough goes one out, one opened far enough one in, and less springs back.
enum SpaceLevel: Hashable, Sendable {
    case session, repo, deck

    /// Where a pinch at `magnification` that began here settles once let go.
    func settles(pinch magnification: CGFloat) -> SpaceLevel {
        if magnification < Zoom.closing {
            switch self {
            case .session: .repo
            case .repo, .deck: .deck
            }
        } else if magnification > Zoom.opening {
            switch self {
            case .session, .repo: .session
            case .deck: .repo
            }
        } else {
            self
        }
    }

    /// The level a space whose zoom is at `progress`, 0 the page and 1 the overview, and whose deck
    /// is at `deck`, 0 the overview and 1 the deck, stands nearest.
    init(progress: CGFloat, deck: CGFloat) {
        self = deck >= 0.5 ? .deck : progress >= 0.5 ? .repo : .session
    }
}
