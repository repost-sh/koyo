import KoyoPhone
import KoyoWire
import SwiftUI

/// A session's screen, pushed on the navigation stack over the home's list as its row is touched,
/// with iOS's own transition and swipe back: its page, a chat's (`SplitChatPage`) or a terminal's
/// (`TerminalPage`), drawn by its tab (`OpenTab`), which the navigator made as it was pushed, on
/// its page's ground; and iOS's navigation bar over it, headed by the session (`SessionHeader`).
/// It goes back to the list once its session is closed, here or on another device.
struct SessionScreen: View {
    let route: Route
    let status: CGFloat
    let screenWidth: CGFloat
    @State private var closing: Session?
    @State private var failure: PhoneFailure?
    @State private var bottomInset: CGFloat
    /// The stack's tab, kept while the screen is mounted so it still draws as it's popped, after
    /// the navigator let it go.
    @State private var heldTab: OpenTab?
    @Environment(Phone.self) private var phone
    @Environment(Navigator.self) private var navigator

    init(route: Route, status: CGFloat, screenWidth: CGFloat, initialBottom: CGFloat) {
        self.route = route
        self.status = status
        self.screenWidth = screenWidth
        _bottomInset = State(initialValue: initialBottom)
    }

    var body: some View {
        let tab = navigator.existingStackTab(for: route) ?? heldTab
        let worktree = worktree(for: route)
        let insets = EdgeInsets(
            top: status + Metrics.Header.height,
            leading: 0,
            bottom: bottomInset,
            trailing: 0
        )
        Group {
            if let tab {
                page(tab: tab, worktree: worktree, insets: insets)
                    .ignoresSafeArea()
            } else {
                Color.clear.ignoresSafeArea()
            }
        }
        .background {
            GeometryReader { screen in
                Color.clear
                    .onChange(of: screen.safeAreaInsets.bottom, initial: true) { _, now in
                        if bottomInset != now { bottomInset = now }
                    }
            }
        }
        .sessionGround(of: tab, showing: route.session, in: worktree)
        .overlay(alignment: .top) {
            FailureBanner(failure: failure, host: phone.device(route.session.host))
                .padding(.top, status + Metrics.Header.height)
        }
        .navigationBarTitleDisplayMode(.inline)
        .toolbarVisibility(.visible, for: .navigationBar)
        .toolbarBackgroundVisibility(.hidden, for: .navigationBar)
        .toolbar {
            SessionScreenToolbar(
                route: route,
                stop: tab?.stop,
                width: Metrics.Page.headerWidth(for: screenWidth),
                make: make,
                closeTab: { session in
                    if let tab { closeFocus(session, tab: tab) }
                }
            )
        }
        .confirmation(
            about: $closing,
            asked: \.askBeforeClosing,
            answer: Words.close,
            answerID: "confirm-close"
        ) { session in
            if let tab { closeNow(session, tab: tab) }
        }
        .onAppear {
            if let live = navigator.existingStackTab(for: route) {
                heldTab = live
                live.bringBack()
            }
        }
        .onDisappear {
            tab?.putAway()
        }
        .onChange(of: tab?.ended == true) { _, ended in
            if ended { navigator.pop(route) }
        }
    }

    @ViewBuilder
    private func page(tab: OpenTab, worktree: Worktree?, insets: EdgeInsets) -> some View {
        switch tab {
        case .chat(let chatTab):
            SplitChatPage(tab: chatTab, worktree: worktree, insets: insets)
        case .terminal(let terminalTab):
            TerminalPage(tab: terminalTab, worktree: worktree, insets: insets)
        }
    }

    private func worktree(for route: Route) -> Worktree? {
        switch route {
        case .chat(let host, let chat):
            guard let cwd = phone.threads[host]?.first(where: { $0.id == chat.id })?.cwd else {
                return nil
            }
            return phone.projects.lazy
                .flatMap(\.worktrees)
                .first { $0.host == host && $0.holds(cwd) }
        case .terminal(let host, let record):
            guard let path = record.worktree?.path else { return nil }
            return phone.projects.lazy
                .flatMap(\.worktrees)
                .first { $0.host == host && $0.path == path }
        }
    }

    private func make(_ kind: SessionKind, in worktree: Worktree) {
        Task { failure = await navigator.make(kind, in: worktree) }
    }

    private func closeFocus(_ session: Session, tab: OpenTab) {
        tab.askToClose(session) { target in
            if target.askBeforeClosing != nil {
                closing = target
            } else {
                closeNow(target, tab: tab)
            }
        }
    }

    private func closeNow(_ session: Session, tab: OpenTab) {
        guard session.id == route.session else {
            Task { failure = await phone.perform(session.closeRequest) }
            return
        }
        Task { await tab.close() }
    }
}

/// The header of a session's screen, `width` wide, kept apart so building the pool's directory
/// stays out of `SessionScreen.body` and the keyboard's frames don't build it again: iOS's back
/// button to the list, then the tab's badge, stacked for a tab of a Mac's layout with several
/// panes, and title, and under them its worktree, which lists the worktrees with sessions open, a
/// worktree picked opening its first session in place of this one. Its menu makes a terminal or a
/// chat in the tab's worktree, stops a chat's turn while one works (`stop`), closes it, and opens
/// Settings; for a session a tab of a Mac's layout shows, it splits and closes the pane shown and
/// moves and closes the tab too (`PaneMenu`), and closing the session is called so. On the tab's
/// info, which is always there, nothing is offered to close, and it names the chat the info is
/// about. While the pool lists the session in no worktree, there's none.
private struct SessionScreenToolbar: ToolbarContent {
    let route: Route
    /// Stops the tab's chat's turn; nil while none works.
    let stop: (() -> Void)?
    let width: CGFloat
    let make: (SessionKind, Worktree) -> Void
    let closeTab: (Session) -> Void
    @Environment(Phone.self) private var phone
    @Environment(Navigator.self) private var navigator

    var body: some ToolbarContent {
        let directory = Directory(
            phone,
            host: navigator.host,
            shown: navigator.shown,
            open: route.session
        )
        if let found = directory.place(of: route.session) {
            let tab = navigator.panes.tab(showing: found.session.id, in: found.place.worktree)
            let shownSession =
                navigator.panes.headed(in: tab).flatMap { Session.open($0, on: phone) }
                ?? found.session
            let closes = navigator.panes.shown.page(of: tab) != .info
            SessionToolbar(width: width) {
                SessionHeader(
                    session: shownSession,
                    stacked: tab.panes.count > 1,
                    repos: directory.withSessions,
                    place: found.place
                ) { chosen in
                    navigator.open(firstOf: chosen)
                }
            } actions: {
                if let mac = tab.mac {
                    PaneMenu(tab: tab, mac: mac, worktree: found.place.worktree)
                }
                Section {
                    Button(Words.newTab, systemImage: "plus") {
                        make(.terminal, found.place.worktree)
                    }
                    Button(Words.makeChat, systemImage: SessionKind.chat.symbol) {
                        make(.chat, found.place.worktree)
                    }
                }
                Section {
                    if let stop {
                        Button(Words.stop, systemImage: "stop", action: stop)
                    }
                    if closes {
                        Button(
                            tab.mac == nil ? shownSession.closing : Words.closeSession,
                            systemImage: "xmark"
                        ) {
                            closeTab(shownSession)
                        }
                    }
                }
                SettingsMenuSection()
            }
        }
    }
}
