import CoreGraphics

/// The overview's cards at their own size, two by two, as Rex lays them out (`Metrics.Overview`):
/// each card's picture, its caption under it, row after row from the top, with room left at the
/// bottom for the host and the worktree.
struct OverviewGrid: Equatable {
    /// The width the cards are laid out across.
    let width: CGFloat

    var cardWidth: CGFloat { max(0, (width - 2 * Metrics.Overview.side - Metrics.Overview.gap) / 2) }
    var cardHeight: CGFloat { cardWidth / Metrics.Overview.aspect }

    /// Where the picture of the card at `index` sits.
    func picture(at index: Int) -> CGRect {
        let column = CGFloat(index % 2)
        let row = CGFloat(index / 2)
        return CGRect(
            x: Metrics.Overview.side + column * (cardWidth + Metrics.Overview.gap),
            y: Metrics.Overview.top + row * (cardHeight + Metrics.Overview.caption),
            width: cardWidth,
            height: cardHeight
        )
    }

    /// How tall `count` cards stand, with the room under them.
    func height(of count: Int) -> CGFloat {
        let rows = CGFloat((count + 1) / 2)
        return Metrics.Overview.top + rows * (cardHeight + Metrics.Overview.caption) + Metrics.Overview.bottom
    }
}

/// The overview and a tab's page as one space at two zooms: at 0 the tab's card fills the page,
/// at 1 the grid stands at its own size. Between them the whole grid scales about the tab's card,
/// its neighbours at the same scale around it, coming in from off the screen as it shrinks; the
/// tab's card itself goes from the page's shape to its own, and rows under it keep clear of it.
struct Zoom: Equatable {
    /// Where the tab's page is, filling the view.
    let page: CGRect
    /// Where its card's picture is in the grid.
    let card: CGRect

    /// A pinch closing past this, let go, opens the overview; less springs back.
    static let closing: CGFloat = 0.85
    /// A pinch opening past this on a card, let go, opens its tab; less springs back.
    static let opening: CGFloat = 1.15

    /// How much larger the grid is drawn when the tab's card fills the page.
    var pageScale: CGFloat { card.width > 0 ? max(1, page.width / card.width) : 1 }

    /// The grid's scale at `progress`.
    func scale(_ progress: CGFloat) -> CGFloat {
        pageScale + (1 - pageScale) * progress
    }

    /// Where the tab's card is at `progress`: the page, its card, or between.
    func focus(_ progress: CGFloat) -> CGRect {
        CGRect(
            x: page.minX + (card.minX - page.minX) * progress,
            y: page.minY + (card.minY - page.minY) * progress,
            width: page.width + (card.width - page.width) * progress,
            height: page.height + (card.height - page.height) * progress
        )
    }

    /// Where another card's picture, at `picture` in the grid, is at `progress`: placed about the
    /// tab's card at the grid's scale, a row under it moved down by how much taller the tab's
    /// card stands than its own at that scale.
    func place(_ picture: CGRect, at progress: CGFloat) -> CGRect {
        let scale = scale(progress)
        let focus = focus(progress)
        var y = focus.minY + scale * (picture.minY - card.minY)
        if picture.minY > card.minY { y += focus.height - scale * card.height }
        return CGRect(
            x: focus.minX + scale * (picture.minX - card.minX),
            y: y,
            width: picture.width * scale,
            height: picture.height * scale
        )
    }

    /// The progress of a pinch at `magnification` that began at progress `start`: the grid's
    /// scale follows the fingers, between the page's and its own.
    func progress(pinch magnification: CGFloat, from start: CGFloat) -> CGFloat {
        guard pageScale > 1 else { return start }
        let scale = min(pageScale, max(1, self.scale(start) * magnification))
        return (pageScale - scale) / (pageScale - 1)
    }

    /// How much a card's caption shows at `progress`: the tab's only once it's well on its way
    /// to a card, from 0.3 to 0.6, so its page, up close or pinched a little, shows nothing of the
    /// overview; the others' always, which are off the page.
    static func caption(ringed: Bool, at progress: CGFloat) -> CGFloat {
        ringed ? min(1, max(0, (progress - 0.3) / 0.3)) : 1
    }

    /// How far the tab's outline has become the white ring at `progress`: slowly at first, so it
    /// stays a thin grey outline while the card is large and is the ring only near the grid.
    static func ring(at progress: CGFloat) -> CGFloat {
        progress * progress
    }

    /// Where a pinch at `magnification` that began at `start` settles once let go: the overview
    /// for one closed far enough on the page, the page for one opened far enough on the overview,
    /// else where it began.
    static func settles(pinch magnification: CGFloat, from start: CGFloat) -> CGFloat {
        if start < 0.5 { return magnification < closing ? 1 : 0 }
        return magnification > opening ? 0 : 1
    }
}
