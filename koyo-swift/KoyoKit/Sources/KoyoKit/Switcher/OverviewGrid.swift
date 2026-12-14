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

    /// How far a page of `count` cards can be dragged up in a view `height` tall.
    func room(for count: Int, in height: CGFloat) -> CGFloat {
        max(0, self.height(of: count) - height)
    }

    /// How far a page of `count` cards is dragged up so its card at `index` stands clear of the
    /// overview's bottom in a view `height` tall.
    func offset(revealing index: Int, of count: Int, in height: CGFloat) -> CGFloat {
        let needed =
            picture(at: index).maxY + Metrics.Overview.caption
            - (height - bottom - Metrics.Overview.bottom)
        return needed.clamped(to: 0...room(for: count, in: height))
    }

    /// The card under `location` on a page of `count` cards dragged up `offset`, each reaching half
    /// a caption above and below its picture.
    func card(at location: CGPoint, of count: Int, offset: CGFloat) -> Int? {
        (0..<count).first { index in
            picture(at: index).offsetBy(dx: 0, dy: -offset)
                .insetBy(dx: 0, dy: -Metrics.Overview.caption / 2)
                .contains(location)
        }
    }

    /// Where a page, as wide as the grid, shows from in its card at the grid's own size: so far
    /// down that its first line, `Metrics.Page.top` under the header, stands
    /// `Metrics.Overview.miniatureTop` under the card's top.
    var crop: CGFloat {
        guard cardWidth > 0 else { return 0 }
        return top + Metrics.Page.top - Metrics.Overview.miniatureTop * width / cardWidth
    }
}
