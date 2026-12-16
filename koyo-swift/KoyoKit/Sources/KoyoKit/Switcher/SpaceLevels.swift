import KoyoPhone
import KoyoWire
import SwiftUI

/// The zoom space's two outer levels in a view of `size`, as `space` has them: the overview's
/// pages (`RepoPager`) transforming directly into the active repository's card on the deck
/// (`DeckCard`) over a lightweight backdrop (`DeckBackdrop`), with neighbor repository cards
/// (`RepoPicture` + `DeckCard`) interleaved in the same z-order once the deck opens. Swiping with
/// one finger (`DeckSwipe`) pans the deck immediately without competing with a two-finger pinch.
struct SpaceLevels: View {
    let space: Space
    let repos: [Directory.Repo]
    let shown: Project.Key?
    let size: CGSize
    let failures: [DeviceKey: String]
    let made: (DeviceKey, PhoneFailure?) -> Void
    let close: (Session) -> Void
    /// Defers mounting neighbor repository cards past frame 1 of entering the deck so the active
    /// page begins shrinking immediately on the first pinch frame.
    @State private var neighborsReady = false

    var body: some View {
        let layout = DeckLayout(page: size)
        let context = space.context
        let liveID = space.deckFrom ?? shown
        let liveIndex = repos.firstIndex { $0.id == liveID } ?? 0
        let liveRepo = repos.indices.contains(liveIndex) ? repos[liveIndex] : nil
        let liveInDeck = space.deckShown && (space.hidden == nil || space.hidden == space.deckFrom)
        let liveMode: DeckCard.Mode =
            if !space.deckShown {
                .passthrough
            } else if liveInDeck {
                .deck(zooming: space.hidden == space.deckFrom, interactive: space.deckAtRest)
            } else {
                .hidden
            }
        ZStack(alignment: .topLeading) {
            DeckBackdrop(
                motion: space.motion,
                atRest: space.deckAtRest,
                dismiss: space.dismissDeck
            )
            .zIndex(-1000)
            RepoPager(
                space: space,
                repos: repos,
                size: size,
                context: space.deckAtRest ? context.still : context,
                underHeader: space.heading == 0 && space.tab?.scrollsUnderHeader == true,
                failures: failures,
                made: made,
                close: close
            )
            .allowsHitTesting(!space.deckShown)
            .accessibilityHidden(space.deckShown)
            .modifier(
                DeckCard(
                    motion: space.motion,
                    layout: layout,
                    name: liveRepo?.name,
                    index: liveIndex,
                    mode: liveMode,
                    open: { if let liveRepo { space.zoomInto(liveRepo) } }
                )
            )
            .zIndex(space.deckShown ? Double(liveIndex) : 0)
            if space.deckShown, neighborsReady, repos.count > 1 {
                neighbors(layout: layout, context: context.inDeck, liveInDeck: liveInDeck)
            }
        }
        .frame(width: size.width, height: size.height, alignment: .topLeading)
        .gesture(
            DeckSwipe(
                enabled: space.deckAtRest,
                changed: { translation in
                    space.swipeDeck(translation: translation, step: layout.step, count: repos.count)
                },
                ended: { velocity in
                    space.endDeckSwipe(velocity: velocity, step: layout.step, count: repos.count)
                }
            )
        )
        .task(id: space.deckShown) {
            guard space.deckShown else {
                neighborsReady = false
                return
            }
            await Task.yield()
            if space.deckShown { neighborsReady = true }
        }
    }

    /// Neighbor repository cards in the same z-order as the live overview pager.
    @ViewBuilder
    private func neighbors(
        layout: DeckLayout,
        context: CardContext,
        liveInDeck: Bool
    ) -> some View {
        ForEach(Array(repos.enumerated()), id: \.element.id) { index, repo in
            let zooming = repo.id == space.hidden
            let skipped = liveInDeck && repo.id == space.deckFrom
            if !skipped, RepoDeck.shows(index: index, anchor: space.deckAnchor, zooming: zooming) {
                RepoPicture(
                    repo: repo,
                    context: context,
                    offset: space.offsets[repo.id] ?? 0,
                    title: space.titles[repo.id] ?? Metrics.Home.titleRow,
                    folded: space.navigator.folded
                )
                .modifier(
                    DeckCard(
                        motion: space.motion,
                        layout: layout,
                        name: repo.name,
                        index: index,
                        mode: .deck(zooming: zooming, interactive: space.deckAtRest),
                        open: { space.zoomInto(repo) }
                    )
                )
                .environment(\.terminalZoom, Metrics.Deck.scale)
                .zIndex(Double(index))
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

/// What sits behind the deck's cards, fading in with `motion.deck` and taking touches off the
/// cards to dismiss the deck when at rest.
struct DeckBackdrop: View {
    let motion: SpaceMotion
    let atRest: Bool
    let dismiss: () -> Void

    var body: some View {
        Palette.deckBackdrop
            .ignoresSafeArea()
            .contentShape(.rect)
            .onTapGesture {
                if atRest { dismiss() }
            }
            .allowsHitTesting(atRest)
            .accessibilityElement()
            .accessibilityLabel(Words.close)
            .accessibilityAddTraits(.isButton)
            .accessibilityIdentifier("deck-backdrop")
            .accessibilityHidden(!atRest)
            .modifier(DeckShows(motion: motion))
    }
}
