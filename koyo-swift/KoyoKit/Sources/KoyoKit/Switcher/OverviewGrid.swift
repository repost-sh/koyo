import CoreGraphics

/// A repository's page of the overview at its own size, on a canvas that runs behind the status
/// bar and under the screen's bottom edge: under the repository's name, each of its worktrees a
/// section, the worktree's name on the line the home's list gives it (`WorktreeHeader`), then its
/// cards as Rex lays them out (`Metrics.Overview`), two by two, each card's picture with its
/// caption under it, row after row; a worktree's name stands as far from the captions before it as
/// from its cards, and a section folded away keeps its name alone; room is left at the bottom for
/// the overview's bottom.
struct OverviewGrid: Equatable {
    /// The width the cards are laid out across.
    let width: CGFloat
    /// Where the first worktree's name starts, under the repository's.
    let top: CGFloat
    /// The room the overview's bottom takes from the screen's bottom edge.
    let bottom: CGFloat
    /// Where a session's page starts, under the header iOS draws over it up close, which a card
    /// shows its page from (`crop`).
    let page: CGFloat
    /// How many cards each worktree's section shows, in order, none for one folded away.
    var sections: [Int] = []

    var cardWidth: CGFloat {
        max(0, (width - 2 * Metrics.Overview.side - Metrics.Overview.gap) / 2)
    }
    var cardHeight: CGFloat { cardWidth / Metrics.Overview.aspect }

    /// How many cards the page shows.
    var count: Int { sections.reduce(0, +) }

    /// Where section `section`'s name stands, over its cards, where the home's list puts a
    /// worktree's name.
    func header(of section: Int) -> CGRect {
        CGRect(
            x: Metrics.Home.side,
            y: start(of: section),
            width: max(0, width - 2 * Metrics.Home.side),
            height: Metrics.Home.worktreeRow
        )
    }

    /// Where the picture of the card at `index`, counting across the sections in their order,
    /// sits.
    func picture(at index: Int) -> CGRect {
        let spot = spot(of: index)
        let column = CGFloat(spot.at % 2)
        let row = CGFloat(spot.at / 2)
        return CGRect(
            x: Metrics.Overview.side + column * (cardWidth + Metrics.Overview.gap),
            y: header(of: spot.section).maxY + Metrics.Home.worktreeGap + row
                * (cardHeight + Metrics.Overview.caption),
            width: cardWidth,
            height: cardHeight
        )
    }

    /// How tall the page stands, with the room under its cards.
    var height: CGFloat {
        end(of: sections.count - 1) + Metrics.Overview.bottomGap + bottom
    }

    /// How far the page can be dragged up in a view `height` tall.
    func room(in height: CGFloat) -> CGFloat {
        max(0, self.height - height)
    }

    /// How far the page is dragged up so its card at `index` stands clear of the overview's
    /// bottom in a view `height` tall.
    func offset(revealing index: Int, in height: CGFloat) -> CGFloat {
        let needed =
            picture(at: index).maxY + Metrics.Overview.caption
            - (height - bottom - Metrics.Overview.bottomGap)
        return needed.clamped(to: 0...room(in: height))
    }

    /// Whether any of the card at `index` is in sight on the page dragged up `offset` in a view
    /// `height` tall: under the status bar, its bottom `top`, and over the overview's bottom.
    func shows(_ index: Int, offset: CGFloat, in height: CGFloat, under top: CGFloat) -> Bool {
        let shown = picture(at: index).offsetBy(dx: 0, dy: -offset)
        return shown.maxY > top && shown.minY < height - bottom
    }

    /// How far the page is dragged up so section `section` starts under the status bar, its
    /// bottom `status`, as the first stands under the repository's name: the first, from the
    /// page's top.
    func offset(showing section: Int, under status: CGFloat, in height: CGFloat) -> CGFloat {
        guard section > 0 else { return 0 }
        return (start(of: section) - status - Metrics.Home.top).clamped(to: 0...room(in: height))
    }

    /// The card under `location` on the page dragged up `offset`, each reaching half a caption
    /// above and below its picture, or the nearest card when a pinch's midpoint lands in a gap,
    /// margin or header; nil only when the grid has no cards.
    func nearestCard(at location: CGPoint, offset: CGFloat) -> Int? {
        var best: (index: Int, distance: CGFloat)?
        for index in 0..<count {
            let distance = distanceSquared(
                from: location,
                to: cardBounds(at: index, offset: offset)
            )
            if distance == 0 { return index }
            if best.map({ distance < $0.distance }) ?? true {
                best = (index, distance)
            }
        }
        return best?.index
    }

    private func cardBounds(at index: Int, offset: CGFloat) -> CGRect {
        picture(at: index)
            .offsetBy(dx: 0, dy: -offset)
            .insetBy(dx: 0, dy: -Metrics.Overview.caption / 2)
    }

    private func distanceSquared(from point: CGPoint, to rect: CGRect) -> CGFloat {
        let dx = max(rect.minX - point.x, 0, point.x - rect.maxX)
        let dy = max(rect.minY - point.y, 0, point.y - rect.maxY)
        return dx * dx + dy * dy
    }

    /// Where a page, as wide as the grid, shows from in its card at the grid's own size: so far
    /// down that its first line, `Metrics.Page.top` under the header, stands
    /// `Metrics.Overview.miniatureTop` under the card's top.
    var crop: CGFloat {
        guard cardWidth > 0 else { return 0 }
        return page + Metrics.Page.top - Metrics.Overview.miniatureTop * width / cardWidth
    }

    /// Where section `section` starts: under the repository's name, or as far under the captions
    /// of the section before as its cards stand under its name, or under the name of one folded
    /// away as the list stands one worktree under another.
    private func start(of section: Int) -> CGFloat {
        guard section > 0 else { return top }
        let shown = sections[section - 1] > 0
        return end(of: section - 1) + (shown ? Metrics.Home.worktreeGap : Metrics.Home.hostGap)
    }

    /// Where section `section` ends: the bottom of its last row's captions, or of its name when
    /// it shows no card.
    private func end(of section: Int) -> CGFloat {
        guard section >= 0 else { return top }
        let header = header(of: section)
        let rows = CGFloat((sections[section] + 1) / 2)
        guard rows > 0 else { return header.maxY }
        return header.maxY + Metrics.Home.worktreeGap + (rows - 1)
            * (cardHeight + Metrics.Overview.caption) + cardHeight + Metrics.Overview.captionBand
    }

    /// The section the card at `index` is in, and its place there; past the last, the cards
    /// after it.
    private func spot(of index: Int) -> (section: Int, at: Int) {
        var left = index
        for (section, count) in sections.enumerated() {
            if left < count { return (section, left) }
            left -= count
        }
        return (sections.count, left)
    }
}
