import KoyoPhone
import KoyoWire
import SwiftUI

extension View {
    /// Draws the ground of the page `tab` shows behind a session's screen, and the navigation bar
    /// over it in the appearance that page reads in: of `session`, open in `worktree`, whose tab
    /// it is.
    func sessionGround(
        of tab: OpenTab?,
        showing session: SessionID?,
        in worktree: Worktree?
    ) -> some View {
        modifier(SessionGround(tab: tab, session: session, worktree: worktree))
    }
}

/// Reads which pane shows, and a terminal's ground, apart from the screen it's on, so moving
/// between a tab's panes redraws nothing but the ground and the bar.
private struct SessionGround: ViewModifier {
    @Environment(\.palette) private var palette
    let tab: OpenTab?
    let session: SessionID?
    let worktree: Worktree?
    @Environment(Navigator.self) private var navigator
    /// The system's appearance, which all but a terminal's page is drawn in.
    @Environment(\.colorScheme) private var system

    func body(content: Content) -> some View {
        let terminal = tab?.terminals.ground(of: shown)
        let scheme = tab?.terminals.appearance(of: shown, beside: system) ?? .dark
        content
            .background {
                (tab == nil ? palette.canvas : terminal?.color ?? palette.chat)
                    .environment(\.colorScheme, scheme)
                    .ignoresSafeArea()
            }
            .toolbarColorScheme(scheme, for: .navigationBar)
    }

    /// The session in the pane shown; nil for a pane of none.
    private var shown: SessionID? {
        guard let session else { return nil }
        return navigator.panes.standing(in: navigator.panes.tab(showing: session, in: worktree))
    }
}

extension PaneTerminals {
    /// The appearance the pane of `session` reads in: dark over a dark terminal's ground, light
    /// over a light one's, and `system`, the system's, beside anything else.
    fileprivate func appearance(
        of session: SessionID?,
        beside system: ColorScheme
    ) -> ColorScheme {
        ground(of: session).map { $0.isDark ? .dark : .light } ?? system
    }
}

extension View {
    /// Drawn in the appearance the pane of `session` reads in, among `terminals`, in the theme's
    /// colours for it; in the system's before there are any.
    func reading(as session: SessionID?, of terminals: PaneTerminals?) -> some View {
        modifier(ReadsAsPane(session: session, terminals: terminals))
    }
}

private struct ReadsAsPane: ViewModifier {
    let session: SessionID?
    let terminals: PaneTerminals?
    @Environment(\.theme) private var theme
    @Environment(\.colorScheme) private var system

    func body(content: Content) -> some View {
        content
            .themed(theme)
            .environment(
                \.colorScheme,
                terminals?.appearance(of: session, beside: system) ?? system
            )
    }
}
