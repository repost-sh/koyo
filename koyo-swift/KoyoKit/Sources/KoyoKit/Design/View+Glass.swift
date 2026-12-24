import SwiftUI

extension View {
    /// Drawn as a round glass control `side` points across, floating over what's under it, as
    /// the terminal's `+` is: it answers a touch as glass does.
    func glassCircle(side: CGFloat = 44) -> some View {
        frame(width: side, height: side)
            .contentShape(.circle)
            .glassEffect(.regular.interactive(), in: .circle)
    }

    /// Drawn on a glass capsule floating over what's under it, as a group of the key bar's keys
    /// is; `interactive`, it answers a touch as glass does, as a capsule that is a button does.
    /// Over what's written on `ground`, the glass takes most of its colour, so the words under it
    /// don't read through its own.
    func glassCapsule(interactive: Bool = false, over ground: Color? = nil) -> some View {
        let glass = Glass.regular.tint(ground?.opacity(0.8))
        return glassEffect(interactive ? glass.interactive() : glass, in: .capsule)
    }

    /// Drawn on the card code is shown on, the theme's terminal ground, `edged` with a hairline.
    func codeCard(cornerRadius: CGFloat, edged: Bool = false) -> some View {
        modifier(CodeCard(cornerRadius: cornerRadius, edged: edged))
    }

    /// Drawn on a card raised over the canvas, with a hairline around it.
    func card(cornerRadius: CGFloat = 20) -> some View {
        modifier(RaisedCard(cornerRadius: cornerRadius))
    }
}

/// The card code is shown on, in the palette's colours (`View.codeCard`).
private struct CodeCard: ViewModifier {
    let cornerRadius: CGFloat
    let edged: Bool
    @Environment(\.palette) private var palette

    func body(content: Content) -> some View {
        content
            .background(
                palette.terminalCard,
                in: .rect(cornerRadius: cornerRadius, style: .continuous)
            )
            .overlay {
                if edged {
                    RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                        .strokeBorder(palette.hairline, lineWidth: 0.5)
                }
            }
    }
}

/// A card raised over the canvas, in the palette's colours (`View.card`).
private struct RaisedCard: ViewModifier {
    let cornerRadius: CGFloat
    @Environment(\.palette) private var palette

    func body(content: Content) -> some View {
        content
            .background(palette.card, in: .rect(cornerRadius: cornerRadius, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                    .strokeBorder(palette.hairline, lineWidth: 0.5)
            }
    }
}
