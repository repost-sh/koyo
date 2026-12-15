import SwiftUI

/// Every repository shown, as a deck, as iOS's app switcher shows apps (`DeckLayout`): each a card
/// that is its overview's page as it stands, the whole screen shrunk with the screen's corners and
/// no frame, its worktrees' sections and their live cards, its name over it; each later card lying
/// over the one before, a little larger, those before the middle one stacked in strips at the
/// leading edge and dimmed. Swiped across, it moves along by a card with the swipe's momentum and
/// settles a card in the middle (`SpaceMotion.deckAt`), a swipe begun on a card moving the deck
/// rather than opening the card, as in iOS's app switcher. A card touched zooms into its
/// repository's overview from where it stands (`open`); a touch off the cards closes the deck
/// (`dismiss`). As the deck comes and goes (`SpaceMotion.deck`), the card of the page it zooms
/// from and to, `space.hidden`, grows from its place to the whole screen and back, the others
/// coming and going around it. Only the cards in sight are drawn, and live.
struct RepoDeck: View {
    let space: Space
    let repos: [Directory.Repo]
    let layout: DeckLayout
    let context: CardContext
    /// Zooms into a repository's overview from its card.
    let open: (Directory.Repo) -> Void
    let dismiss: () -> Void
    /// Where the deck stood as the swipe under way began.
    @State private var swiped: CGFloat?

    var body: some View {
        let motion = space.motion
        ZStack(alignment: .topLeading) {
            Color.clear
                .contentShape(.rect)
                .modifier(DeckShows(motion: motion))
                .onTapGesture(perform: dismiss)
                .accessibilityElement()
                .accessibilityLabel(Words.close)
                .accessibilityAddTraits(.isButton)
                .accessibilityIdentifier("deck-backdrop")
            ForEach(Array(repos.enumerated()), id: \.element.id) { index, repo in
                DeckPlace(
                    motion: motion,
                    layout: layout,
                    index: index,
                    zooming: repo.id == space.hidden
                ) { places, label in
                    DeckCard(
                        repo: repo,
                        places: places,
                        label: label,
                        picture: RepoPicture(
                            repo: repo,
                            context: context,
                            offset: space.offsets[repo.id] ?? 0,
                            title: space.titles[repo.id] ?? Metrics.Home.titleRow,
                            folded: space.navigator.folded
                        )
                    ) {
                        open(repo)
                    }
                }
                .zIndex(Double(index))
            }
        }
        .frame(width: layout.page.width, height: layout.page.height)
        .highPriorityGesture(swiping)
        .environment(\.terminalZoom, Metrics.Deck.scale)
    }

    /// A swipe across: the cards follow the finger a place a `step`, and let go, settle a card
    /// along, the next or the one before as the swipe's momentum carries them, never further. It
    /// goes before a card's touch once the finger moves, so a swipe that begins on a card isn't
    /// a touch that opens it.
    private var swiping: some Gesture {
        DragGesture(minimumDistance: 8)
            .onChanged { drag in
                let start = swiped ?? space.motion.deckAt
                swiped = start
                let last = CGFloat(max(0, repos.count - 1))
                space.motion.deckAt = (start - drag.translation.width / layout.step)
                    .clamped(to: -0.4...(last + 0.4))
            }
            .onEnded { drag in
                let start = (swiped ?? space.motion.deckAt).rounded()
                swiped = nil
                let carried =
                    space.motion.deckAt
                    - (drag.predictedEndTranslation.width - drag.translation.width) / layout.step
                let last = CGFloat(max(0, repos.count - 1))
                let target = carried.rounded().clamped(to: (start - 1)...(start + 1))
                    .clamped(to: 0...last)
                withAnimation(Zoom.settling()) { space.motion.deckAt = target }
            }
    }
}

/// A card of the deck at its place, `index`, as the deck stands now (`SpaceMotion.deckAt`): drawn
/// only while it's near enough the middle to show, shrunk and moved to where iOS's app switcher
/// would stand it; the card `zooming` between its page and its place grows to the whole screen as
/// the deck goes and is there at once, the others coming with the deck. Read here frame by frame,
/// so a swipe or a zoom redraws nothing the card holds; its name shows as `label` of itself.
private struct DeckPlace<Card: View>: View {
    let motion: SpaceMotion
    let layout: DeckLayout
    let index: Int
    let zooming: Bool
    @ViewBuilder let card: (CGFloat, Double) -> Card

    var body: some View {
        let places = CGFloat(index) - motion.deckAt
        if places > -3, places < 2 {
            let slot = layout.slot(places)
            let frame = zooming ? layout.frame(toward: slot, at: motion.deck) : slot
            card(places, zooming ? Double(motion.deck) : 1)
                .frame(width: layout.page.width, height: layout.page.height, alignment: .topLeading)
                .scaleEffect(frame.width / max(1, layout.page.width), anchor: .topLeading)
                .offset(x: frame.minX, y: frame.minY)
                .opacity(zooming ? 1 : Double(motion.deck))
        }
    }
}

/// A repository's card on the deck, `places` from the middle: its overview's page as it stands
/// (`picture`), the whole screen drawn at its size with the screen's corners, its shadow over the
/// card before it, darker the farther left of the middle it stands, touched to zoom into it; and
/// its name over it, at the card's leading edge, showing on the card in the middle and fading a
/// place away, `label` of it while the card zooms.
private struct DeckCard: View {
    let repo: Directory.Repo
    let places: CGFloat
    let label: Double
    let picture: RepoPicture
    let open: () -> Void

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Metrics.Deck.corners, style: .continuous)
        ZStack(alignment: .topLeading) {
            picture
                .background(Palette.canvas)
                .clipShape(shape)
                .overlay { shape.fill(.black.opacity(Metrics.Deck.dim * max(0, -places))) }
                .background {
                    shape.fill(.black)
                        .shadow(color: .black.opacity(0.35), radius: Metrics.Deck.shadow)
                }
                .overlay {
                    Button(action: open) {
                        Color.clear.contentShape(shape)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(repo.name)
                    .accessibilityIdentifier("deck-\(repo.name)")
                }
            Text(repo.name)
                .font(Metrics.Deck.labelFont)
                .foregroundStyle(.primary)
                .lineLimit(1)
                .frame(height: Metrics.Deck.label)
                .padding(.leading, Metrics.Deck.labelInset)
                .offset(y: -Metrics.Deck.label)
                .opacity(label * Double(1 - min(1, abs(places))))
                .accessibilityHidden(true)
        }
    }
}
