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
        let scheme: ColorScheme =
            tab == nil || (terminal?.isDark ?? (system == .dark)) ? .dark : .light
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
        let tab = navigator.panes.tab(showing: session, in: worktree)
        return tab.session(navigator.panes.shown.pane(of: tab))
    }
}

extension View {
    /// Drawn in the appearance the pane of `session` reads in: dark over a dark terminal's ground,
    /// light over a light one's, and the system's beside anything else.
    func reading(as session: SessionID?, of terminals: PaneTerminals) -> some View {
        modifier(ReadsAsPane(session: session, terminals: terminals))
    }
}

private struct ReadsAsPane: ViewModifier {
    let session: SessionID?
    let terminals: PaneTerminals
    @Environment(\.colorScheme) private var system

    func body(content: Content) -> some View {
        let dark = terminals.ground(of: session)?.isDark ?? (system == .dark)
        content.environment(\.colorScheme, dark ? .dark : .light)
    }
}
