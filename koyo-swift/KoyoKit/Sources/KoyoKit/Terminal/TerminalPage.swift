import KoyoPhone
import KoyoWire
import SwiftUI

/// A terminal tab's page, the whole screen: its grid edge to edge in its own background under the
/// header, which floats over its top, `insets` the header's bottom and what it keeps clear at its
/// bottom edge, the keyboard while it's up; and over its bottom edge, the key bar and `+` popover.
/// Drawn by `TabPanes`, so the terminals and chats of a tab of a Mac's layout, or the terminal
/// alone when no tab shows it, and their info share one full-bleed `PaneNavigator`, `PaneStrip`,
/// `SharedKeyBar`, and `LayoutMap`.
struct TerminalPage: View {
    let tab: TerminalTab
    let worktree: Worktree?
    let insets: EdgeInsets
    var strip: Double = 1
    @AppStorage(Preferences.fontSize) private var fontSize: Double
    @AppStorage(Preferences.haptics) private var haptics: Bool
    @AppStorage(Preferences.keys) private var keys: String
    @Environment(Navigator.self) private var navigator

    var body: some View {
        let session = SessionID.terminal(tab.session.key)
        let showing = navigator.panes.tab(showing: session, in: worktree)
        TabPanes(
            tab: showing,
            worktree: worktree,
            terminals: tab.terminals,
            insets: insets,
            chrome: strip,
            follows: true,
            fontSize: fontSize,
            keys: keys
        )
        .onChange(of: showing, initial: true) { _, now in
            navigator.panes.stay(on: now, for: session)
        }
        .onAppear { tab.input.haptics = haptics }
        .onChange(of: haptics) { _, haptics in tab.input.haptics = haptics }
    }
}
