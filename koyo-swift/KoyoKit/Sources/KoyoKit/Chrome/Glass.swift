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
    /// is.
    func glassCapsule() -> some View {
        glassEffect(.regular, in: .capsule)
    }

    /// Drawn on a card raised over the canvas, with a hairline around it.
    func card(cornerRadius: CGFloat = 20) -> some View {
        background(Palette.card, in: .rect(cornerRadius: cornerRadius, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                    .strokeBorder(Palette.hairline.opacity(0.5), lineWidth: 0.5)
            }
    }
}

extension Device {
    /// The symbol a host is drawn with beside its name: a computer, for every host, since the
    /// pool doesn't say which kind of computer a host is.
    var glyph: String { "desktopcomputer" }
}
