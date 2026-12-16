import KoyoPhone
import KoyoWire
import SwiftUI

/// A live chat tab shown up close, mirroring `TerminalPage`: when the chat belongs to a tab of a
/// Mac's layout, delegates to `TabPanes` so chats can be split with new chats or terminals and
/// swiped seamlessly at 120fps with `PaneStrip` and `LayoutMap`; otherwise shows `ChatPage` with
/// the `+` popover above its composer.
struct SplitChatPage: View {
    let tab: ChatTab
    let worktree: Worktree?
    let insets: EdgeInsets
    let composer: CGFloat
    let follows: Bool
    /// The tab of a Mac's layout that showed this chat last, kept once its pane leaves the tab.
    @State private var shownTab: MacTab?
    @AppStorage(Preferences.fontSize) private var fontSize: Double
    @AppStorage(Preferences.haptics) private var haptics: Bool
    @AppStorage(Preferences.keys) private var keys: String
    @Environment(Navigator.self) private var navigator
    @Environment(Phone.self) private var phone

    var body: some View {
        let showing = worktree.flatMap {
            MacTab.showing(.chat(tab.session.key), in: $0, of: phone)
        }
        let paned = showing ?? shownTab.flatMap { MacTab.following($0, of: phone) }
        Group {
            if let paned, let worktree, let terminals = tab.terminals {
                TabPanes(
                    tab: paned,
                    worktree: worktree,
                    terminals: terminals,
                    primaryChat: tab,
                    insets: insets,
                    chrome: composer,
                    follows: follows,
                    fontSize: fontSize,
                    keys: keys
                )
            } else {
                ChatPage(tab: tab, insets: insets, composer: composer, follows: follows) {
                    if let worktree {
                        PlusPicker(
                            accessibilityLabel: Words.newTab,
                            accessibilityID: "new-tab"
                        ) { kind in
                            Task { _ = await navigator.make(kind, in: worktree) }
                        }
                    }
                }
            }
        }
        .onChange(of: showing, initial: true) { _, now in
            if let now { shownTab = now }
        }
        .onAppear { tab.terminals?.input.haptics = haptics }
        .onChange(of: haptics) { _, haptics in tab.terminals?.input.haptics = haptics }
    }
}
