import KoyoPhone
import KoyoWire
import SwiftUI

/// The zoom space's two outer levels in a view of `size`, as `space` has them: the overview's
/// pages (`RepoPager`), and once the deck is on its way, the deck over them (`RepoDeck`), the
/// pages blurred and dimmed under it, as iOS's app switcher stands its apps over the home screen
/// (`DeckBackdrop`), following nothing, touched and said aloud no more, and left as they stand
/// for the deck to give way to; the page the deck came from shrinking into its card, and a card
/// touched growing back into its page, as iOS's app switcher shrinks an app into its card; a touch
/// off the cards zooms back into the one the deck came from.
struct SpaceLevels: View {
    let space: Space
    let repos: [Directory.Repo]
    let size: CGSize
    let failures: [DeviceKey: String]
    let made: (DeviceKey, PhoneFailure?) -> Void
    let close: (Session) -> Void

    var body: some View {
        let layout = DeckLayout(page: size)
        let context = space.context
        ZStack(alignment: .topLeading) {
            RepoPager(
                space: space,
                repos: repos,
                size: size,
                context: space.deckShown ? context.still : context,
                underHeader: space.heading == 0 && space.tab?.scrollsUnderHeader == true,
                failures: failures,
                made: made,
                close: close
            )
            .allowsHitTesting(!space.deckShown)
            .accessibilityHidden(space.deckShown)
            if space.deckShown {
                DeckBackdrop(motion: space.motion)
                RepoDeck(
                    space: space,
                    repos: repos,
                    layout: layout,
                    context: context,
                    open: space.zoomInto,
                    dismiss: space.dismissDeck
                )
                .allowsHitTesting(space.deckAtRest)
            }
        }
    }
}

/// What shows as the deck comes: as much of it as the deck has come (`SpaceMotion.deck`).
struct DeckShows: ViewModifier {
    let motion: SpaceMotion

    func body(content: Content) -> some View {
        content.opacity(motion.deck)
    }
}

/// What the deck stands on, as iOS's app switcher stands on the home screen: the overview's pages
/// under it, under a thick blur and dimmed, coming as the deck does.
struct DeckBackdrop: View {
    let motion: SpaceMotion

    var body: some View {
        ZStack {
            Rectangle().fill(.thickMaterial)
            Color.black.opacity(0.18)
        }
        .ignoresSafeArea()
        .allowsHitTesting(false)
        .accessibilityHidden(true)
        .modifier(DeckShows(motion: motion))
    }
}
