import KoyoPhone
import KoyoWire
import SwiftUI

/// A terminal tab's page, the whole screen: its grid edge to edge in its own background under the
/// header, which floats over its top, `insets` the header's bottom and what it keeps clear at its
/// bottom edge, the keyboard while it's up; and over its bottom edge, `TerminalBottomBar` with the
/// key bar or keyboard trigger and `+` popover. When the terminal belongs to a tab of a Mac's
/// layout, delegates to `TabPanes` so terminals and chats in the same split tab share one
/// full-bleed `PaneNavigator`, `PaneStrip`, and `LayoutMap`.
struct TerminalPage: View {
    let tab: TerminalTab
    let title: String
    let worktree: Worktree?
    let insets: EdgeInsets
    var strip: Double = 1
    /// The tab of a Mac's layout that showed the page's terminal last, which the page stays on
    /// once its terminal's pane leaves it.
    @State private var shownTab: MacTab?
    @AppStorage(Preferences.fontSize) private var fontSize: Double
    @AppStorage(Preferences.haptics) private var haptics: Bool
    @AppStorage(Preferences.keys) private var keys: String
    @Environment(Navigator.self) private var navigator
    @Environment(Phone.self) private var phone

    var body: some View {
        let showing = worktree.flatMap {
            MacTab.showing(.terminal(tab.session.key), in: $0, of: phone)
        }
        let paned = showing ?? shownTab.flatMap { MacTab.following($0, of: phone) }
        Group {
            if let paned, let worktree {
                TabPanes(
                    tab: paned,
                    worktree: worktree,
                    terminals: tab.terminals,
                    insets: insets,
                    chrome: strip,
                    follows: true,
                    fontSize: fontSize,
                    keys: keys
                )
            } else {
                standalone
            }
        }
        .onChange(of: showing, initial: true) { _, now in
            if let now { shownTab = now }
        }
        .onAppear { tab.input.haptics = haptics }
        .onChange(of: haptics) { _, haptics in tab.input.haptics = haptics }
    }

    private var standalone: some View {
        @Bindable var tab = tab
        let shownKeys = KeyBarKeys(stored: keys).shown
        return PaneView(session: tab.session, input: tab.input, name: title, fontSize: fontSize)
            .overlay(alignment: .top) {
                FailureBanner(
                    failure: tab.activeSession.failure,
                    host: phone.device(tab.activeSession.key.host)
                )
            }
            .padding(.top, insets.top)
            .safeAreaInset(edge: .bottom, spacing: 0) {
                TerminalBottomBar(
                    input: tab.input,
                    keys: shownKeys,
                    insets: insets,
                    chrome: strip,
                    compose: { tab.composing = true }
                ) {
                    PlusPicker(
                        accessibilityLabel: Words.newTab,
                        accessibilityID: "new-tab",
                        disabled: worktree == nil
                    ) { kind in
                        guard let worktree else { return }
                        Task { tab.session.failure = await navigator.make(kind, in: worktree) }
                    }
                }
            }
            .background(tab.background.color)
            .environment(\.colorScheme, tab.background.isDark ? .dark : .light)
            .sheet(isPresented: $tab.composing) {
                ComposeSheet(input: tab.input)
            }
            .confirmation(
                about: $tab.busy,
                asked: Words.closeBusyTerminal,
                answer: Words.close,
                answerID: "confirm-close"
            ) { _ in
                Task { await tab.activeSession.close() }
            }
    }
}

/// Shared bottom bar for terminal panes (standalone or split): renders `accessory` above `KeyBar`
/// while the keyboard is up, or beside a dedicated glass keyboard button while hidden.
struct TerminalBottomBar<Accessory: View>: View {
    let input: TerminalInput
    let keys: [AccessoryKey]
    let insets: EdgeInsets
    let chrome: CGFloat
    let compose: () -> Void
    @ViewBuilder let accessory: () -> Accessory

    var body: some View {
        if input.keyboard {
            VStack(spacing: 6) {
                accessory()
                KeyBar(input: input, keys: keys, compose: compose) {
                    ShortcutsMenu(input: input)
                }
            }
            .padding(.bottom, insets.bottom)
        } else {
            HStack(spacing: 8) {
                accessory()
                Button {
                    input.showKeyboard()
                } label: {
                    Image(systemName: "keyboard")
                        .font(Metrics.Keys.plusGlyph)
                        .frame(width: Metrics.Keys.plus.width, height: Metrics.Keys.plus.height)
                        .glassCapsule(interactive: true)
                }
                .buttonStyle(.plain)
                .foregroundStyle(.primary)
                .accessibilityLabel(Words.showKeyboard)
                .accessibilityIdentifier("show-keyboard")
            }
            .opacity(chrome)
            .padding(.bottom, Metrics.Page.plusBottom + insets.bottom)
        }
    }
}
