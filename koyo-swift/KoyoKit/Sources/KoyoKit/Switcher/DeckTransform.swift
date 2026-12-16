import SwiftUI

/// A card of the deck at `index`, transformed frame by frame from `deck` (0 its overview page, 1
/// the deck) and `deckAt` (which card sits in the middle): a geometry effect so neither pinching
/// nor swiping re-evaluates what the card holds.
struct DeckTransform: GeometryEffect {
    let layout: DeckLayout
    let index: Int
    let zooming: Bool
    var deck: CGFloat
    var deckAt: CGFloat

    nonisolated var animatableData: AnimatablePair<CGFloat, CGFloat> {
        get { AnimatablePair(deck, deckAt) }
        set {
            deck = newValue.first
            deckAt = newValue.second
        }
    }

    func effectValue(size: CGSize) -> ProjectionTransform {
        let places = CGFloat(index) - deckAt
        let slot = layout.slot(places)
        let frame = zooming ? layout.frame(toward: slot, at: deck) : slot
        let scale = frame.width / max(1, layout.page.width)
        return ProjectionTransform(
            CGAffineTransform(
                a: scale,
                b: 0,
                c: 0,
                d: scale,
                tx: frame.minX,
                ty: frame.minY
            )
        )
    }
}

/// Renders either the live overview pager or a neighbor repository picture as a card on the deck:
/// clips with screen corners, darkens left-stacked cards (`DeckDim`), casts the card's shadow,
/// labels the centered card (`DeckLabel`), offers a tap target when interactive, and applies the
/// frame-by-frame transform (`DeckFrame`). Keeps card chrome unmounted while passing through so
/// normal overview and session rendering pays no shadow or overlay cost, and keeps `motion` reads
/// isolated to leaf modifiers so pinching and swiping never re-evaluate the card's content.
struct DeckCard: ViewModifier {
    /// How this view participates in the deck.
    enum Mode: Equatable {
        /// Full-screen overview or session; no deck chrome, transform armed at identity.
        case passthrough
        /// Replaced by a neighbor card while zooming into another repository.
        case hidden
        /// Active card on the deck; `zooming` grows from its slot to full screen as `deck` falls.
        case deck(zooming: Bool, interactive: Bool)

        var inDeck: Bool {
            if case .deck = self { true } else { false }
        }

        var zooming: Bool {
            if case .deck(let zooming, _) = self { zooming } else { false }
        }

        var interactive: Bool {
            if case .deck(_, let interactive) = self { interactive } else { false }
        }
    }

    let motion: SpaceMotion
    let layout: DeckLayout
    let name: String?
    let index: Int
    let mode: Mode
    let open: () -> Void

    func body(content: Content) -> some View {
        let inDeck = mode.inDeck
        let shape = RoundedRectangle(
            cornerRadius: inDeck ? Metrics.Deck.corners : 0,
            style: .continuous
        )
        content
            .background {
                if inDeck { Palette.canvas }
            }
            .clipShape(shape)
            .overlay {
                if inDeck {
                    DeckDim(motion: motion, index: index, shape: shape)
                }
            }
            .background {
                if inDeck {
                    shape
                        .fill(.black)
                        .shadow(color: .black.opacity(0.35), radius: Metrics.Deck.shadow)
                        .modifier(DeckShows(motion: motion))
                }
            }
            .overlay {
                if mode.interactive, let name {
                    Button(action: open) {
                        Color.clear.contentShape(shape)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(name)
                    .accessibilityIdentifier("deck-\(name)")
                }
            }
            .overlay(alignment: .topLeading) {
                if inDeck, let name {
                    DeckLabel(name: name, motion: motion, index: index, zooming: mode.zooming)
                }
            }
            .frame(width: layout.page.width, height: layout.page.height, alignment: .topLeading)
            .modifier(DeckFrame(motion: motion, layout: layout, index: index, mode: mode))
    }
}

/// Leaf modifier reading `motion.deck` and `motion.deckAt` every frame to drive `DeckTransform`,
/// visibility opacity, and hit testing without invalidating card chrome or content. Always reads
/// `motion` even in `.passthrough` so observation is armed before frame 1 of a pinch.
private struct DeckFrame: ViewModifier {
    let motion: SpaceMotion
    let layout: DeckLayout
    let index: Int
    let mode: DeckCard.Mode

    func body(content: Content) -> some View {
        let rawDeck = motion.deck
        let rawDeckAt = motion.deckAt
        let frame = state(deck: rawDeck, deckAt: rawDeckAt)
        content
            .modifier(
                DeckTransform(
                    layout: layout,
                    index: index,
                    zooming: frame.zooming,
                    deck: frame.deck,
                    deckAt: frame.deckAt
                )
            )
            .opacity(frame.opacity)
            .allowsHitTesting(frame.hitTestable)
    }

    private struct Frame {
        let deck: CGFloat
        let deckAt: CGFloat
        let zooming: Bool
        let opacity: Double
        let hitTestable: Bool
    }

    private func state(deck: CGFloat, deckAt: CGFloat) -> Frame {
        switch mode {
        case .passthrough:
            return Frame(
                deck: 0,
                deckAt: CGFloat(index),
                zooming: true,
                opacity: 1,
                hitTestable: true
            )
        case .hidden:
            return Frame(
                deck: 0,
                deckAt: CGFloat(index),
                zooming: true,
                opacity: 0,
                hitTestable: false
            )
        case .deck(let zooming, let interactive):
            let places = CGFloat(index) - deckAt
            let visible = zooming || (places > -3 && places < 2)
            return Frame(
                deck: deck,
                deckAt: deckAt,
                zooming: zooming,
                opacity: visible ? (zooming ? 1 : Double(deck)) : 0,
                hitTestable: interactive && visible
            )
        }
    }
}

/// Darkens a deck card the farther left of the middle it sits, reading `motion.deckAt` alone.
private struct DeckDim: View {
    let motion: SpaceMotion
    let index: Int
    let shape: RoundedRectangle

    var body: some View {
        let places = CGFloat(index) - motion.deckAt
        shape
            .fill(.black.opacity(Metrics.Deck.dim * max(0, -places)))
            .allowsHitTesting(false)
    }
}

/// A deck card's repository title over its leading edge, fading in with `motion.deck` while
/// zooming and out a place away from `motion.deckAt`.
private struct DeckLabel: View {
    let name: String
    let motion: SpaceMotion
    let index: Int
    let zooming: Bool

    var body: some View {
        let places = CGFloat(index) - motion.deckAt
        let shown = zooming ? Double(motion.deck) : 1
        Text(name)
            .font(Metrics.Deck.labelFont)
            .foregroundStyle(.primary)
            .lineLimit(1)
            .frame(height: Metrics.Deck.label)
            .padding(.leading, Metrics.Deck.labelInset)
            .offset(y: -Metrics.Deck.label)
            .opacity(shown * Double(1 - min(1, abs(places))))
            .accessibilityHidden(true)
    }
}
