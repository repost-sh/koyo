import KoyoPhone
import KoyoWire
import SwiftUI

/// A terminal tab's page, the whole screen: its grid edge to edge in its own background under the
/// header, which floats over its top, `insets` the header's bottom and what it keeps clear at its
/// bottom edge, the keyboard while it's up; and over its bottom edge, while the keyboard is up,
/// the key bar above it, with a `+` over the bar that opens another terminal in the same
/// worktree, or holds the other sessions it can make; with the keyboard away, the `+` alone at
/// the bottom, which the page's card, as it shrinks, keeps at its own bottom, `lift` higher, and
/// fades (`strip`). Its chrome reads light or dark on its background.
struct TerminalPage: View {
    let tab: TerminalTab
    let title: String
    let worktree: Worktree?
    let insets: EdgeInsets
    var lift: CGFloat = 0
    var strip: Double = 1
    @AppStorage(Preferences.fontSize) private var fontSize: Double
    @AppStorage(Preferences.haptics) private var haptics: Bool
    @AppStorage(Preferences.keys) private var keys: String
    @Environment(Navigator.self) private var navigator
    @Environment(Phone.self) private var phone

    var body: some View {
        @Bindable var tab = tab
        PaneView(session: tab.session, input: tab.input, name: title, fontSize: fontSize)
            .overlay(alignment: .top) {
                FailureBanner(
                    failure: tab.session.failure,
                    host: phone.device(tab.session.key.host)
                )
            }
            .padding(.top, insets.top)
            .safeAreaInset(edge: .bottom, spacing: 0) {
                if tab.input.keyboard {
                    VStack(spacing: 6) {
                        more
                        KeyBar(
                            input: tab.input,
                            keys: KeyBarKeys(stored: keys).shown,
                            compose: { tab.composing = true }
                        ) {
                            ShortcutsMenu(input: tab.input)
                        }
                    }
                    .padding(.bottom, insets.bottom)
                } else {
                    more
                        .opacity(strip)
                        .offset(y: -lift)
                        .padding(.bottom, Metrics.Page.plusBottom + insets.bottom)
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
                Task { await tab.session.close() }
            }
            .onAppear { tab.input.haptics = haptics }
            .onChange(of: haptics) { _, haptics in tab.input.haptics = haptics }
    }

    /// The `+` over the key bar: another terminal in the worktree at a touch, and held, the other
    /// sessions it can make there.
    private var more: some View {
        Menu {
            Button(Words.makeChat, systemImage: SessionKind.chat.symbol) {
                guard let worktree else { return }
                Task { tab.session.failure = await navigator.makeChat(in: worktree) }
            }
        } label: {
            Image(systemName: "plus")
                .font(Metrics.Keys.plusGlyph)
                .frame(width: Metrics.Keys.plus.width, height: Metrics.Keys.plus.height)
                .glassCapsule(interactive: true)
        } primaryAction: {
            guard let worktree else { return }
            Task { tab.session.failure = await navigator.makeTerminal(in: worktree) }
        }
        .buttonStyle(.plain)
        .disabled(worktree == nil)
        .accessibilityLabel(Words.newTab)
        .accessibilityIdentifier("new-tab")
    }
}
