import KoyoPhone
import KoyoWire
import SwiftUI

/// Dedicated `NavigationStack` screen for opening a chat or terminal from Home's List mode:
/// pushes immediately on tap with native iOS stack transitions and interactive swipe-back,
/// mounting `SplitChatPage` or `TerminalPage` directly without any `TabSpace` overview/deck
/// machinery.
struct SessionScreen: View {
    let route: Route
    let status: CGFloat
    let screenWidth: CGFloat
    let onChoose: (Directory.Place) -> Void
    let onOverview: () -> Void
    @State private var closing: Session?
    @State private var failure: PhoneFailure?
    @State private var bottomInset: CGFloat
    /// Captures the stack's live `SpaceTab` while mounted so outgoing pop animations render
    /// cleanly without recreating a tab after `Navigator.pruneStackTabs()` releases it.
    @State private var heldTab: SpaceTab?
    @Environment(Phone.self) private var phone
    @Environment(Navigator.self) private var navigator
    @Environment(\.colorScheme) private var scheme

    init(
        route: Route,
        status: CGFloat,
        screenWidth: CGFloat,
        initialBottom: CGFloat,
        onChoose: @escaping (Directory.Place) -> Void,
        onOverview: @escaping () -> Void
    ) {
        self.route = route
        self.status = status
        self.screenWidth = screenWidth
        _bottomInset = State(initialValue: initialBottom)
        self.onChoose = onChoose
        self.onOverview = onOverview
    }

    var body: some View {
        let tab = navigator.existingStackTab(for: route) ?? heldTab
        let isDark = tab?.isDark(in: scheme) != false
        let insets = EdgeInsets(
            top: status + Metrics.Header.height,
            leading: 0,
            bottom: bottomInset,
            trailing: 0
        )
        Group {
            if let tab {
                page(tab: tab, worktree: worktree(for: route), insets: insets)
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
        .background {
            (tab?.ground ?? Palette.canvas)
                .environment(\.colorScheme, isDark ? .dark : .light)
                .ignoresSafeArea()
        }
        .overlay(alignment: .top) {
            FailureBanner(failure: failure, host: phone.device(route.session.host))
                .padding(.top, status + Metrics.Header.height)
        }
        .navigationBarTitleDisplayMode(.inline)
        .toolbarVisibility(.visible, for: .navigationBar)
        .toolbarBackgroundVisibility(.hidden, for: .navigationBar)
        .toolbarColorScheme(isDark ? .dark : .light, for: .navigationBar)
        .toolbar {
            SessionScreenToolbar(
                route: route,
                tab: tab,
                width: Metrics.Page.headerWidth(for: screenWidth),
                onChoose: onChoose,
                onOverview: onOverview,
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
    private func page(tab: SpaceTab, worktree: Worktree?, insets: EdgeInsets) -> some View {
        switch tab {
        case .chat(let chatTab):
            SplitChatPage(
                tab: chatTab,
                worktree: worktree,
                insets: insets,
                composer: 1,
                follows: true
            )
        case .terminal(let terminalTab):
            let title =
                phone.terminalLists[route.session.host]?
                .first { $0.record.handle == terminalTab.record.handle }
                .map { Session.terminal(host: route.session.host, $0).title }
                ?? terminalTab.record.title ?? terminalTab.record.name
            TerminalPage(
                tab: terminalTab,
                title: title,
                worktree: worktree,
                insets: insets,
                strip: 1
            )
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

    private func make(_ kind: SessionKind, in worktree: Worktree?) {
        guard let worktree else { return }
        Task { failure = await navigator.make(kind, in: worktree) }
    }

    private func closeFocus(_ session: Session, tab: SpaceTab) {
        tab.askToClose(session) { target in
            if target.askBeforeClosing != nil {
                closing = target
            } else {
                closeNow(target, tab: tab)
            }
        }
    }

    private func closeNow(_ session: Session, tab: SpaceTab) {
        guard session.id == route.session else {
            Task { failure = await phone.perform(session.closeRequest) }
            return
        }
        Task { await tab.close() }
    }
}

/// Isolated toolbar content for `SessionScreen` so `Directory` construction stays out of
/// `SessionScreen.body` and keyboard inset frames do not rebuild the pool directory.
private struct SessionScreenToolbar: ToolbarContent {
    let route: Route
    let tab: SpaceTab?
    let width: CGFloat
    let onChoose: (Directory.Place) -> Void
    let onOverview: () -> Void
    let make: (SessionKind, Worktree?) -> Void
    let closeTab: (Session) -> Void
    @Environment(Phone.self) private var phone
    @Environment(Navigator.self) private var navigator

    var body: some ToolbarContent {
        let directory = Directory(
            phone,
            host: navigator.host,
            shown: navigator.shown,
            query: "",
            open: route.session
        )
        SwitcherToolbar(
            found: directory.place(of: route.session),
            repos: directory.paged,
            shown: true,
            width: width,
            overview: onOverview,
            choose: onChoose,
            make: make,
            closeTab: closeTab,
            stop: tab?.stop
        )
    }
}
