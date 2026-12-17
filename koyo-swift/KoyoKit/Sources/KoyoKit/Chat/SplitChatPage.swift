import KoyoPhone
import KoyoWire
import SwiftUI

/// A live chat tab shown up close, mirroring `TerminalPage`: drawn by `TabPanes`, so the panes of
/// the tab of a Mac's layout that shows the chat, or the chat alone when no tab does, and their
/// info are swiped seamlessly at 120fps with `PaneStrip` and `LayoutMap`.
struct SplitChatPage: View {
    let tab: ChatTab
    let worktree: Worktree?
    let insets: EdgeInsets
    let composer: CGFloat
    let follows: Bool
    @AppStorage(Preferences.fontSize) private var fontSize: Double
    @AppStorage(Preferences.haptics) private var haptics: Bool
    @AppStorage(Preferences.keys) private var keys: String
    @Environment(Navigator.self) private var navigator

    var body: some View {
        let session = SessionID.chat(tab.session.key)
        let showing = navigator.panes.tab(showing: session, in: worktree)
        TabPanes(
            tab: showing,
            worktree: worktree,
            terminals: tab.terminals,
            primaryChat: tab,
            insets: insets,
            chrome: composer,
            follows: follows,
            fontSize: fontSize,
            keys: keys
        )
        .onChange(of: showing, initial: true) { _, now in
            navigator.panes.stay(on: now, for: session)
        }
        .onAppear { tab.terminals.input.haptics = haptics }
        .onChange(of: haptics) { _, haptics in tab.terminals.input.haptics = haptics }
    }
}
