import CoreGraphics
import Observation

/// What moves frame by frame in the zoom space: where it is between its levels as a pinch or a
/// settle moves it, the zoom, 0 the tab's page and 1 the overview, and the deck, 0 a repository's
/// overview and 1 the deck; where the deck's cards stand, as the place of the card in the
/// middle, a part of a place while a swipe moves them; and what the tab's page keeps clear at its
/// bottom, the keyboard while it's up, which follows the keyboard as it comes and goes. Only what
/// draws the move reads it, each a transform or an outline (`ZoomEffect`, `RingedFrame`, the
/// deck's places), and the tab's live page alone reads its bottom, so a frame of the move, or of
/// the keyboard, lays out no card.
@MainActor
@Observable
final class SpaceMotion {
    var progress: CGFloat = 1
    var deck: CGFloat = 0
    var deckAt: CGFloat = 0
    var slide: CGFloat = 0
    var bottom: CGFloat = 0
    /// Discrete threshold of `bottom` over the page's resting safe area, so bars that only care
    /// whether the keyboard is up don't re-evaluate on every frame of interactive dismissal.
    var keyboardUp = false
}
