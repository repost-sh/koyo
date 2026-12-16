import CoreGraphics

/// The overview and a tab's page as one space at two zooms: at 0 the tab's card fills the page,
/// at 1 the grid stands at its own size. Between them the whole grid, laid out once at its own
/// size, is one transform: scaled about the tab's card, its neighbours at the same scale around
/// it, coming in from off the screen as it shrinks. The tab's card holds its page drawn at the
/// page's size, shrunk to the card's width from where the card shows it (`crop`), and shows more
/// of it the nearer the page it is, the whole page at 0 (`window`), over the cards around it.
struct Zoom: Equatable {
    /// Where the tab's page is, filling the view.
    let page: CGRect
    /// Where its card's picture is in the grid.
    let card: CGRect
    /// Where the page shows from in its card at the grid's own size (`OverviewGrid.crop`).
    let crop: CGFloat

    /// A pinch closing past this, let go, zooms out a level (`SpaceLevel`); less springs back.
    static let closing: CGFloat = 0.85
    /// A pinch opening past this, let go, zooms in a level; less springs back.
    static let opening: CGFloat = 1.15
    /// How far a pinch's scale must move from 1 before picking or reversing direction on the
    /// overview: ignores touch-down finger pad squish on 120 Hz touchscreens while feeling
    /// immediate.
    static let pinchDeadzone: CGFloat = 0.015

    /// How much larger the grid is drawn when the tab's card fills the page.
    var pageScale: CGFloat { card.width > 0 ? max(1, page.width / card.width) : 1 }

    /// The grid's scale at `progress`.
    func scale(_ progress: CGFloat) -> CGFloat {
        pageScale + (1 - pageScale) * progress
    }

    /// The grid's one transform at `progress`: scaled by `scale(progress)` about the tab's card,
    /// whose page, drawn in it from `crop`, fills the view at 0, the grid at its own size at 1.
    func transform(_ progress: CGFloat) -> CGAffineTransform {
        let scale = scale(progress)
        let x = page.minX + (card.minX - page.minX) * progress
        let y = page.minY + crop + (card.minY - page.minY - crop) * progress
        return CGAffineTransform(
            a: scale,
            b: 0,
            c: 0,
            d: scale,
            tx: x - scale * card.minX,
            ty: y - scale * card.minY
        )
    }

    /// The part of its page the tab's card shows at `progress`, in the card's own terms at the
    /// grid's size: the whole page at 0, which runs above and below the card, and the card at 1.
    func window(_ progress: CGFloat) -> CGRect {
        let progress = progress.clamped(to: 0...1)
        let top = -crop / pageScale
        let bottom = (page.height - crop) / pageScale
        let shownTop = top * (1 - progress)
        let shownBottom = bottom + (card.height - bottom) * progress
        return CGRect(x: 0, y: shownTop, width: card.width, height: shownBottom - shownTop)
    }

    /// The progress of a pinch at `magnification` that began at progress `start`: the grid's
    /// scale follows the fingers between the page's and its own, and past either it gives less
    /// and less, so let go it springs back.
    func progress(pinch magnification: CGFloat, from start: CGFloat) -> CGFloat {
        guard pageScale > 1 else { return start }
        let wanted = self.scale(start) * magnification
        let scale =
            if wanted < 1 {
                1 - Self.give(1 - wanted, most: Self.stretch)
            } else if wanted > pageScale {
                pageScale + Self.give(wanted - pageScale, most: Self.stretch * pageScale)
            } else {
                wanted
            }
        return (pageScale - scale) / (pageScale - 1)
    }

    /// The most the grid's scale goes past either end of the pinch, as a share of that end's.
    static let stretch: CGFloat = 0.12

    /// How far a pinch `past` an end goes, at most `most`: as far at first, less and less after.
    static func give(_ past: CGFloat, most: CGFloat) -> CGFloat {
        most * past / (most + past)
    }

    /// The progress a pinch's `velocity`, its magnification's change a second, moves at, begun at
    /// progress `start`.
    func progressVelocity(pinch velocity: CGFloat, from start: CGFloat) -> CGFloat {
        guard pageScale > 1 else { return 0 }
        return -scale(start) * velocity / (pageScale - 1)
    }

    /// How much the tab's card's caption shows at `progress`: only once it's well on its way to a
    /// card, from 0.3 to 0.6, so its page, up close or pinched a little, shows nothing of the
    /// overview.
    static func caption(at progress: CGFloat) -> CGFloat {
        ((progress - 0.3) / 0.3).clamped(to: 0...1)
    }

    /// How far the tab's outline has become the ring at `progress`: slowly at first, so it stays
    /// a thin grey outline while the card is large and is the ring only near the grid.
    static func ring(at progress: CGFloat) -> CGFloat {
        let progress = progress.clamped(to: 0...1)
        return progress * progress
    }

    /// How round the tab's card is at `progress`, at the grid's size: square up close, as the
    /// page is, and the card's own a little way out.
    static func corners(at progress: CGFloat) -> CGFloat {
        Metrics.Overview.corners * (progress / 0.12).clamped(to: 0...1)
    }
}
