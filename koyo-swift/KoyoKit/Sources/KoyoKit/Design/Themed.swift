import KoyoWire
import SwiftUI

extension View {
    /// Drawn in `theme`, a Mac's colour theme, in the appearance shown: its palette in the
    /// environment, its accent as the tint and its text as what words are written in. With no
    /// theme yet, as before the core starts, in what's around it: at the root, the system's
    /// colours.
    func themed(_ theme: MacTheme?) -> some View {
        modifier(Themed(theme: theme))
    }
}

/// What `View.themed` draws in.
private struct Themed: ViewModifier {
    let theme: MacTheme?
    @Environment(\.colorScheme) private var colorScheme

    func body(content: Content) -> some View {
        if let theme {
            let palette = Palette(theme.scheme(dark: colorScheme == .dark))
            content
                .environment(\.palette, palette)
                .tint(palette.accent)
                .foregroundStyle(palette.text)
        } else {
            content
        }
    }
}
