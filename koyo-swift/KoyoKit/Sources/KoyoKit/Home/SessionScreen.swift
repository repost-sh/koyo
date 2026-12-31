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
    /// The chat whose library is open.
    @State private var library: ChatKey?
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
        let worktree = phone.worktrees.worktree(of: route.session)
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
                terminals: tab?.terminals,
                stop: tab?.stop,
                width: Metrics.Page.headerWidth(for: screenWidth),
                make: make,
                showLibrary: { library = $0 },
                closeTab: { session in
                    if let tab { closeFocus(session, tab: tab) }
                }
            )
        }
        .sheet(item: $library) { key in
            PictureLibrary(session: phone.chat(key))
        }
        .closeConfirmation(about: $closing, asked: \.askBeforeClosing) { session in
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

/// The header of a session's screen, `width` wide, kept apart so the keyboard's frames don't draw
/// it again: iOS's back button to the list, then the tab's badge, stacked for a tab of a Mac's
/// layout with several panes, and title, and under them its worktree, which lists the worktrees
/// with sessions open, a worktree picked opening its first session in place of this one. It reads
/// its session and its worktree alone, the worktrees with sessions open only while they're listed.
/// Its menu makes a terminal or a chat in the tab's worktree, shows a chat's pictures all together
/// (`PictureLibrary`), stops a chat's turn while one works (`stop`), closes it, and opens Settings;
/// for a session a tab of a Mac's layout shows, it splits and closes the pane shown and moves and
/// closes the tab too (`PaneMenu`), and closing the session is called so. On the tab's info, which
/// is always there, nothing is offered to close, and it names the chat the info is about. While the
/// home lists the session in no worktree, there's none.
private struct SessionScreenToolbar: ToolbarContent {
    let route: Route
    /// The terminals of the tab, over whose ground the header reads; nil before the tab opens.
    let terminals: PaneTerminals?
    /// Stops the tab's chat's turn; nil while none works.
    let stop: (() -> Void)?
    let width: CGFloat
    let make: (SessionKind, Worktree) -> Void
    let showLibrary: (ChatKey) -> Void
    let closeTab: (Session) -> Void
    @Environment(Phone.self) private var phone
    @Environment(Navigator.self) private var navigator

    var body: some ToolbarContent {
        if let session = Session.open(route.session, on: phone),
            let worktree = phone.worktrees.worktree(of: session.id)
        {
            let tab = navigator.panes.tab(showing: session.id, in: worktree)
            let shownSession =
                navigator.panes.headed(in: tab).flatMap { Session.open($0, on: phone) }
                ?? session
            let closes = navigator.panes.shown.page(of: tab) != .info
            SessionToolbar(width: width) {
                SessionHeader(
                    session: shownSession,
                    stacked: tab.panes.count > 1,
                    worktree: worktree,
                    open: route.session
                ) { chosen in
                    navigator.open(firstOf: chosen)
                }
                .reading(as: navigator.panes.standing(in: tab), of: terminals)
            } actions: {
                if let mac = tab.mac {
                    PaneMenu(tab: tab, mac: mac, worktree: worktree) {
                        closeTab(shownSession)
                    }
                }
                Section {
                    Button(Words.newTab, systemImage: "plus") {
                        make(.terminal, worktree)
                    }
                    Button(Words.makeChat, systemImage: SessionKind.chat.symbol) {
                        make(.chat, worktree)
                    }
                }
                if case .chat(let chat) = shownSession.id {
                    Section {
                        Button(Words.media, systemImage: "photo.on.rectangle") {
                            showLibrary(chat)
                        }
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
        } else if case .chat(let host, let ref) = route {
            let chat = phone.chat(ChatKey(host: host, thread: ref.id))
            SessionToolbar(width: width) {
                HStack(spacing: 8) {
                    ProviderMark(provider: chat.thread?.provider, size: 18)
                    Text(Words.chatTitle(chat.thread?.title ?? ""))
                        .font(.headline)
                        .lineLimit(1)
                }
            } actions: {
                if let stop {
                    Button(Words.stop, systemImage: "stop", action: stop)
                }
                SettingsMenuSection()
            }
        }
    }
}
