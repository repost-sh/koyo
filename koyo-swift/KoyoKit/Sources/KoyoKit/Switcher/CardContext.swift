import KoyoPhone
import SwiftUI

/// What every card of the zoom space is drawn with, the same for every frame of a zoom: where the
/// zoom is, which only the tab's card's outline reads (`motion`); the tab, whose card draws its
/// live page; the status bar's bottom, which a page's name stands under, where a session's page
/// starts under its header, the room the overview's bottom takes, what a page keeps clear at its
/// bottom and the room a chat's composer takes over it; the space's size, which a card is a
/// picture of; and where the space stands as the last
/// zoom settled: resting on the tab's
/// page, which then shows as it is and alone (`upClose`), at rest on the overview, whose cards
/// open at a touch (`touchable`), and the scale the tab's page was last drawn at (`drawn`); and
/// whether the cards follow their sessions, as they do but up close (`live`).
@MainActor
struct CardContext {
    let motion: SpaceMotion
    let focus: SessionID?
    let tab: SpaceTab?
    let status: CGFloat
    let header: CGFloat
    let chrome: CGFloat
    let pageBottom: CGFloat
    let composer: CGFloat
    let viewport: CGSize
    let upClose: Bool
    let touchable: Bool
    let drawn: CGFloat
    var live: Bool
    /// Whether live animations (`TimelineView` glows, clocks, composer rim, word reveal) may run:
    /// paused while any zoom or deck transition is in flight so animations never contend with it.
    var animating = true
    var deck = false

    /// Where `session`'s page shows from in its card on `grid`: a terminal's from its first line,
    /// as Rex's (`OverviewGrid.crop`); a chat's so its newest rows, just over its composer's room,
    /// stand at the card's bottom, as its page keeps them at its end.
    func crop(of session: Session, on grid: OverviewGrid) -> CGFloat {
        guard case .chat = session, grid.cardWidth > 0 else { return grid.crop }
        let composerRoom = ComposerRoom.height(for: composer)
        let shown = grid.cardHeight * viewport.width / grid.cardWidth
        return max(0, viewport.height - pageBottom - composerRoom - shown)
    }

    /// The same, its cards following nothing: frozen while the deck rests.
    var still: CardContext {
        var still = self
        still.live = false
        still.animating = false
        return still
    }

    /// The same, drawn for a neighbor card on the deck: following nothing, its chats rendered as
    /// light previews so entering the deck never stalls mounting full chat pages.
    var inDeck: CardContext {
        var deck = still
        deck.deck = true
        return deck
    }
}

extension OverviewGrid {
    /// The grid of `repo`'s page in `context`, its name `title` tall, each of its worktrees a
    /// section, those in `folded` showing no card.
    static func page(
        of repo: Directory.Repo,
        in context: CardContext,
        title: CGFloat,
        folded: Set<String>
    ) -> OverviewGrid {
        OverviewGrid(
            width: context.viewport.width,
            top: context.status + Metrics.Home.top + title + Metrics.Home.hostGap,
            bottom: context.chrome,
            page: context.header,
            sections: repo.places.map { folded.contains($0.id) ? 0 : $0.sessions.count }
        )
    }

    /// The sessions its cards show, of `repo`'s, those of the worktrees in `folded` left out.
    static func cards(of repo: Directory.Repo, folded: Set<String>) -> [Session] {
        repo.places.filter { !folded.contains($0.id) }.flatMap(\.sessions)
    }
}
