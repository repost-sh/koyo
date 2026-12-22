import KoyoWire
import SwiftUI

extension View {
    /// Drawn in `theme`, a Mac's colour theme, in the appearance shown: itself and its palette in
    /// the environment, its accent as the tint and its text as what words are written in. With no
    /// theme yet, as before the core starts, in what's around it: at the root, the system's
    /// colours.
    func themed(_ theme: MacTheme?) -> some View {
        modifier(Themed(theme: theme))
    }
}

extension EnvironmentValues {
    /// The colour theme the screens here are drawn in, which one part of a screen is drawn in again
    /// in another appearance; nil before the core gives a theme.
    @Entry var theme: MacTheme?
}

/// What `View.themed` draws in.
private struct Themed: ViewModifier {
    let theme: MacTheme?
    @Environment(\.colorScheme) private var colorScheme

    func body(content: Content) -> some View {
        if let theme {
            let palette = Palette(theme.scheme(dark: colorScheme == .dark))
            content
                .environment(\.theme, theme)
                .environment(\.palette, palette)
                .tint(palette.accent)
                .foregroundStyle(palette.text)
        } else {
            content
        }
    }
}
