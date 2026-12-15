import KoyoPhone
import KoyoWire
import SwiftUI

/// A repository's page of the overview at the grid's own size, laid out once whatever the zoom:
/// under the status bar its name and menu (`RepoTitle`), then each of its worktrees a section, its
/// name as the home's list heads it (`WorktreeHeader`) over its cards, the tab's drawing its live
/// page, the zoom about it (`zoom`) while it's on this page. Only what falls in `window`, the band
/// of the page in sight, is drawn, so a card out of sight neither follows its session nor moves;
/// and while the space rests on the tab's page, nothing but the tab's page is, the other cards in
/// sight kept as they stand, following nothing, so zooming out shows each as it was
/// (`OverviewCard`).
struct RepoCanvas: View {
    let repo: Directory.Repo
    let grid: OverviewGrid
    let zoom: Zoom?
    let context: CardContext
    let folded: Set<String>
    let window: CGRect
    let failures: [DeviceKey: String]
    let made: (DeviceKey, PhoneFailure?) -> Void
    /// Told how tall its name stands.
    let measured: (CGFloat) -> Void
    let open: (Session) -> Void
    let close: (Session) -> Void
    /// Makes another session the tab, as the tab's page settles on a pane of it.
    let take: (Session) -> Void

    var body: some View {
        let sessions = OverviewGrid.cards(of: repo, folded: folded)
        ZStack(alignment: .topLeading) {
            Color.clear
            if !context.upClose {
                RepoTitle(repo: repo, failures: failures, made: made)
                    .frame(width: max(0, grid.width - 2 * Metrics.Home.side))
                    .onGeometryChange(for: CGFloat.self, of: \.size.height) { measured($0) }
                    .offset(x: Metrics.Home.side, y: context.status + Metrics.Home.top)
                ForEach(Array(repo.places.enumerated()), id: \.element.id) { section, place in
                    let header = grid.header(of: section)
                    if header.intersects(window) {
                        WorktreeHeader(place: place, project: repo.project) { failed in
                            made(place.host.key, failed)
                        }
                        .frame(width: header.width, height: header.height)
                        .offset(x: header.minX, y: header.minY)
                    }
                }
            }
            ForEach(Array(sessions.enumerated()), id: \.element.id) { at, session in
                let picture = grid.picture(at: at)
                let ringed = session.id == context.focus
                if ringed || sight(of: picture).intersects(window) {
                    OverviewCard(
                        session: session,
                        picture: picture,
                        grid: grid,
                        zoom: ringed ? zoom : nil,
                        context: context,
                        open: { open(session) },
                        close: { close(session) },
                        take: take
                    )
                    .zIndex(ringed ? 1 : 0)
                }
            }
        }
    }

    /// Where the card whose picture is at `picture` shows, its caption under it included.
    private func sight(of picture: CGRect) -> CGRect {
        CGRect(
            x: picture.minX,
            y: picture.minY,
            width: picture.width,
            height: picture.height + Metrics.Overview.caption
        )
    }
}

/// A repository's overview page as it stands, scrolled `offset`, at the zoom space's size: what
/// its card on the deck shows, the cards in its sight following their sessions as `context` has
/// them, nothing of it touched.
struct RepoPicture: View {
    let repo: Directory.Repo
    let context: CardContext
    let offset: CGFloat
    let title: CGFloat
    let folded: Set<String>

    var body: some View {
        let size = context.viewport
        RepoCanvas(
            repo: repo,
            grid: OverviewGrid.page(of: repo, in: context, title: title, folded: folded),
            zoom: nil,
            context: context,
            folded: folded,
            window: CGRect(x: 0, y: offset, width: size.width, height: size.height),
            failures: [:],
            made: { _, _ in },
            measured: { _ in },
            open: { _ in },
            close: { _ in },
            take: { _ in }
        )
        .offset(y: -offset)
        .frame(width: size.width, height: size.height, alignment: .topLeading)
        .clipped()
        .allowsHitTesting(false)
        .accessibilityElement(children: .ignore)
        .accessibilityHidden(true)
    }
}
