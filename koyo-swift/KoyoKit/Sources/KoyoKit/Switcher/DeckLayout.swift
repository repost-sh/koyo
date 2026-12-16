import CoreGraphics
import Foundation

/// The deck of every repository laid out on a page of `page`'s size, as iOS's app switcher lays
/// out its apps (`Metrics.Deck`): each card the page shrunk, the one in the middle a little left of
/// the page's middle, each a place to the right a little larger, lying over the one before and
/// standing farther along the farther right it is, so the card before the middle shows a strip and
/// those before it hardly any; and the page zooming from a card, the way back and forth between the
/// deck and a repository's overview. A swipe moves the cards along by `step` a place.
struct DeckLayout: Equatable {
    let page: CGSize

    /// How far a swipe goes to move the cards a place, as far as the card in the middle moves
    /// for it.
    var step: CGFloat {
        page.width * Metrics.Deck.reach * log(Metrics.Deck.spread)
    }

    /// Where a card stands `places` after the middle one, before it for a negative count, a
    /// part of a place while a swipe moves the cards.
    func slot(_ places: CGFloat) -> CGRect {
        let scale = Metrics.Deck.scale * pow(Metrics.Deck.growth, places)
        let width = page.width * scale
        let height = page.height * scale
        return CGRect(
            x: page.width
                * (Metrics.Deck.lead + Metrics.Deck.reach * pow(Metrics.Deck.spread, places)),
            y: page.height * Metrics.Deck.middle - height / 2,
            width: width,
            height: height
        )
    }

    /// Where the card in the middle stands.
    var middle: CGRect { slot(0) }

    /// The card under `location`, as places after the middle one: of two overlapping there, the
    /// later, which lies over the other; nil off the cards.
    func card(at location: CGPoint) -> Int? {
        [2, 1, 0, -1, -2].first { slot(CGFloat($0)).contains(location) }
    }

    /// How many places after the middle one a card stands whose own place in the swipe's row is
    /// `x`, the middle one's being `step` twice from the row's start.
    func places(at x: CGFloat) -> CGFloat {
        step > 0 ? x / step - 2 : 0
    }

    /// Where the page stands zoomed toward `card` at `progress`, 0 the whole page and 1 the card.
    func frame(toward card: CGRect, at progress: CGFloat) -> CGRect {
        CGRect(
            x: card.minX * progress,
            y: card.minY * progress,
            width: page.width + (card.width - page.width) * progress,
            height: page.height + (card.height - page.height) * progress
        )
    }

    /// Where a pinch at `magnification` begun at `start`, 0 the overview and 1 the deck, takes the
    /// deck: the page's scale follows the fingers between its own and a card's.
    func progress(pinch magnification: CGFloat, from start: CGFloat) -> CGFloat {
        let shrink = 1 - Metrics.Deck.scale
        let scale = (1 - shrink * start) * magnification
        return ((1 - scale) / shrink).clamped(to: 0...1)
    }

    /// How fast the deck's progress moves for a pinch moving at `velocity`, its magnification's
    /// change a second, begun at `start`.
    func progressVelocity(pinch velocity: CGFloat, from start: CGFloat) -> CGFloat {
        let shrink = 1 - Metrics.Deck.scale
        guard shrink > 0 else { return 0 }
        return -(1 - shrink * start) * velocity / shrink
    }
}
