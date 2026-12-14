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
/// A terminal a tab of a Mac's layout shows is the page of that tab's panes (`TabPanes`), one at
/// a time, another terminal of it becoming the space's tab as it's settled on (`show`); its `+`
/// splits the pane shown, the pane strip beside it while there are several (`PaneStrip`). Once
/// its pane leaves the tab, closed or moved away, here or on the Mac, the page stays the tab's,
/// on the pane shown in its place, until the tab closes. A close is said at the top, with what
/// brings it back, and a close the Mac refused for chats at work is asked about first.
struct TerminalPage: View {
    let tab: TerminalTab
    let title: String
    let worktree: Worktree?
    let insets: EdgeInsets
    var lift: CGFloat = 0
    var strip: Double = 1
    let show: (Session) -> Void
    /// The tab of a Mac's layout that showed the page's terminal last, which the page stays on
    /// once its terminal's pane leaves it.
    @State private var shownTab: MacTab?
    @AppStorage(Preferences.fontSize) private var fontSize: Double
    @AppStorage(Preferences.haptics) private var haptics: Bool
    @AppStorage(Preferences.keys) private var keys: String
    @Environment(Navigator.self) private var navigator
    @Environment(Phone.self) private var phone

    var body: some View {
        @Bindable var tab = tab
        @Bindable var panes = navigator.panes
        let showing = worktree.flatMap {
            MacTab.showing(.terminal(tab.session.key), in: $0, of: phone)
        }
        let paned = showing ?? shownTab.flatMap { MacTab.following($0, of: phone) }
        screen(paned)
            .overlay(alignment: .top) {
                VStack(spacing: 8) {
                    FailureBanner(
                        failure: tab.session.failure,
                        host: phone.device(tab.session.key.host)
                    )
                    if let failed = panes.failure {
                        FailureBanner(failure: failed.said, host: phone.device(failed.mac))
                    }
                    if let closed = panes.closed {
                        PaneClosedToast(closed: closed) { Task { await panes.undo() } }
                    }
                }
            }
            .padding(.top, insets.top)
            .safeAreaInset(edge: .bottom, spacing: 0) {
                if tab.input.keyboard {
                    VStack(spacing: 6) {
                        more(paned)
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
                    more(paned)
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
            .confirmation(
                about: $panes.atWork,
                asked: { Words.closeChatsAtWork($0.chats) },
                answer: Words.close,
                answerID: "confirm-close"
            ) { refused in
                Task {
                    await panes.close(
                        refused.pane,
                        of: refused.tab,
                        whole: refused.whole,
                        discard: true
                    )
                }
            }
            .onChange(of: showing, initial: true) { _, now in
                if let now { shownTab = now }
            }
            .onAppear { tab.input.haptics = haptics }
            .onChange(of: haptics) { _, haptics in tab.input.haptics = haptics }
    }

    /// The terminal's grid; in a tab of a Mac's layout, among the tab's panes.
    @ViewBuilder
    private func screen(_ paned: MacTab?) -> some View {
        let live = PaneView(session: tab.session, input: tab.input, name: title, fontSize: fontSize)
        if let paned {
            TabPanes(tab: paned, live: tab.session.key, show: show) { live }
        } else {
            live
        }
    }

    /// What's over the key bar: in a tab of a Mac's layout, the pane strip and the `+` that
    /// splits the pane shown; else the `+` that makes another session.
    @ViewBuilder
    private func more(_ paned: MacTab?) -> some View {
        if let paned, let worktree {
            PaneStrip(panes: paned.panes, current: navigator.panes.shownPane(of: paned)) { kind in
                let shown = navigator.panes.shown.shown(in: paned)
                Task { await navigator.panes.split(shown, of: paned, with: kind, in: worktree) }
            }
        } else {
            newSession
        }
    }

    /// The `+` over the key bar: another terminal in the worktree at a touch, and held, the other
    /// sessions it can make there.
    private var newSession: some View {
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
