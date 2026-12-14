import CoreGraphics

/// The overview's cards at their own size, two by two, as Rex lays them out (`Metrics.Overview`),
/// on a canvas that runs behind the header and under the screen's bottom edge: each card's picture,
/// its caption under it, row after row from under the header, with room left at the bottom for the
/// host and the worktree.
struct OverviewGrid: Equatable {
    /// The width the cards are laid out across.
    let width: CGFloat
    /// The header's bottom, which the first row stands under, and the room the screen keeps at its
    /// bottom edge.
    let top: CGFloat
    let bottom: CGFloat

    var cardWidth: CGFloat {
        max(0, (width - 2 * Metrics.Overview.side - Metrics.Overview.gap) / 2)
    }
    var cardHeight: CGFloat { cardWidth / Metrics.Overview.aspect }

    /// Where the picture of the card at `index` sits.
    func picture(at index: Int) -> CGRect {
        let column = CGFloat(index % 2)
        let row = CGFloat(index / 2)
        return CGRect(
            x: Metrics.Overview.side + column * (cardWidth + Metrics.Overview.gap),
            y: top + Metrics.Overview.top + row * (cardHeight + Metrics.Overview.caption),
            width: cardWidth,
            height: cardHeight
        )
    }

    /// How tall `count` cards stand, with the room under them.
    func height(of count: Int) -> CGFloat {
        let rows = CGFloat((count + 1) / 2)
        return top + Metrics.Overview.top + rows * (cardHeight + Metrics.Overview.caption)
            + Metrics.Overview.bottom + bottom
    }

    /// Where a page, as wide as the grid, shows from in its card at the grid's own size: so far
    /// down that its first line, `Metrics.Page.top` under the header, stands
    /// `Metrics.Overview.miniatureTop` under the card's top.
    var crop: CGFloat {
        guard cardWidth > 0 else { return 0 }
        return top + Metrics.Page.top - Metrics.Overview.miniatureTop * width / cardWidth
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
    /// Where the page shows from in its card at the grid's own size (`OverviewGrid.crop`).
    let crop: CGFloat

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

    /// Where the tab's page shows from in its card at `progress`: from its top on the page, from
    /// the grid's crop on the grid.
    func crop(_ progress: CGFloat) -> CGFloat {
        crop * progress.clamped(to: 0...1)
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

    /// How much a card's caption shows at `progress`: the tab's only once it's well on its way
    /// to a card, from 0.3 to 0.6, so its page, up close or pinched a little, shows nothing of the
    /// overview; the others' always, which are off the page.
    static func caption(ringed: Bool, at progress: CGFloat) -> CGFloat {
        ringed ? ((progress - 0.3) / 0.3).clamped(to: 0...1) : 1
    }

    /// How much the page's `+` shows at `progress`: all of it on the page, fading out as the
    /// page shrinks into its card, gone well before the grid.
    static func strip(at progress: CGFloat) -> CGFloat {
        1 - (progress / 0.4).clamped(to: 0...1)
    }

    /// How far the tab's outline has become the white ring at `progress`: slowly at first, so it
    /// stays a thin grey outline while the card is large and is the ring only near the grid.
    static func ring(at progress: CGFloat) -> CGFloat {
        let progress = progress.clamped(to: 0...1)
        return progress * progress
    }

    /// Where a pinch at `magnification` that began at `start` settles once let go: the overview
    /// for one closed far enough on the page, the page for one opened far enough on the overview,
    /// else where it began.
    static func settles(pinch magnification: CGFloat, from start: CGFloat) -> CGFloat {
        if start < 0.5 { return magnification < closing ? 1 : 0 }
        return magnification > opening ? 0 : 1
    }
}
