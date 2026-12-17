import KoyoPhone
import KoyoWire
import SwiftUI

/// A session's tab shown up close, whether opened from a terminal or from a chat, a tab of a Mac's
/// layout or the session alone, and after its panes, always, its info (`InfoPage`): all
/// terminal and chat panes stay mounted and live inside one persistent `PaneNavigator`, so swiping
/// between split panes slides GPU surfaces and chat timelines at 120fps under a single persistent
/// `SharedPaneBar`, `SharedKeyBar`, and top-right `LayoutMap`, while keeping an open soft keyboard
/// seamlessly focused across terminal and chat panes.
struct TabPanes: View {
    let tab: SessionTab
    /// The worktree its sessions work in; nil while the pool's list has none.
    let worktree: Worktree?
    let terminals: PaneTerminals
    var primaryChat: ChatTab?
    let insets: EdgeInsets
    let chrome: CGFloat
    let follows: Bool
    let fontSize: Double
    let keys: String
    @State private var chatTabs: [ChatKey: ChatTab] = [:]
    @State private var focus = PaneFocus()
    @Environment(Navigator.self) private var navigator
    @Environment(Phone.self) private var phone
    @Environment(\.liveAnimations) private var liveAnimations

    private var focusContext: PaneFocus.Context {
        PaneFocus.Context(tab: tab, terminals: terminals, upClose: chrome == 1)
    }

    /// The pane shown, or shown last beside the info.
    private var shownPane: UInt64 {
        navigator.panes.shown.pane(of: tab)
    }

    private var current: TabPage { navigator.panes.shown.page(of: tab) }

    var body: some View {
        @Bindable var terminals = terminals
        @Bindable var panes = navigator.panes
        let current = current
        let insetBottom = insets.bottom
        let context = focusContext
        let toolbarSession =
            tab.info(current)?.terminal.map {
                terminals.session(for: TerminalKey(host: tab.host, terminal: $0))
            } ?? terminals.activeSession
        PaneNavigator(
            layout: tab.layout.withInfo,
            current: Binding(get: { self.current }, set: { navigator.panes.show($0, of: tab) }),
            mapTopInset: insets.top + 8,
            mapGlyph: { $0 == .info ? TabPage.infoSymbol : nil },
            barOffset: { [tab, terminals, focus] page in
                let info = tab.info(page)
                return SharedPaneBar.bottomOffset(
                    for: info,
                    insetBottom: insetBottom,
                    keyboardUp: focus.keyboardUp(with: terminals.input),
                    composerHeight: info.flatMap { focus.composerHeights[$0.pane] }
                )
            },
            toolbarOffset: { [tab, terminals, focus] page in
                SharedKeyBar.bottomOffset(
                    for: tab.info(page),
                    insetBottom: insetBottom,
                    keyboardUp: focus.keyboardUp(with: terminals.input)
                )
            },
            onSwiping: { [phone] in $0 ? phone.holdCards() : phone.letCardsGo() },
            onLanded: { [focus] in focus.transition(to: $0, in: context, phase: .landed) }
        ) { scroll in
            SharedPaneBar(
                tab: tab,
                beside: tab.session(shownPane),
                current: selectedPage,
                scroll: scroll,
                terminals: terminals,
                chrome: chrome,
                split: worktree.map { worktree in { add($0, in: worktree) } }
            )
        } toolbar: {
            SharedKeyBar(
                session: toolbarSession,
                terminals: terminals,
                keys: keys,
                chrome: chrome
            )
        } content: { page, visible in
            pageBody(page, active: page == current, visible: visible)
                .environment(\.liveAnimations, liveAnimations && visible)
                .id(page)
        }
        .background {
            ComposerRoomBridge(focus: focus)
        }
        .overlay(alignment: .top) {
            topBanners(current: current)
        }
        .sheet(isPresented: $terminals.composing) {
            ComposeSheet(input: terminals.input)
        }
        .confirmation(
            about: $terminals.busy,
            asked: Words.closeBusyTerminal,
            answer: Words.close,
            answerID: "confirm-close"
        ) { _ in
            if let target = terminals.activeSession {
                Task { await target.close() }
            }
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
        .onAppear {
            terminals.syncWatchers(for: tab)
            syncChatTabs()
            focus.activateInitial(current, in: tab, terminals: terminals)
        }
        .onChange(of: tab.panes) { _, _ in
            terminals.syncWatchers(for: tab)
            syncChatTabs()
        }
        .onDisappear { navigator.panes.leaveInfo(of: tab) }
        .onChange(of: current) { _, now in
            if focus.lastPage != now {
                focus.transition(to: now, in: focusContext, phase: .preparing)
            }
        }
        .onChange(of: chrome == 1) { _, upClose in
            if !upClose { focus.clearChatFocus() }
        }
    }

    private func topBanners(current: TabPage) -> some View {
        VStack(spacing: 8) {
            if let activeTerminal = terminals.activeSession,
                tab.info(current)?.terminal != nil
            {
                FailureBanner(
                    failure: activeTerminal.failure,
                    host: phone.device(activeTerminal.key.host)
                )
            }
            if let failed = navigator.panes.failure {
                FailureBanner(failure: failed.said, host: phone.device(failed.mac))
            }
            if let closed = navigator.panes.closed {
                PaneClosedToast(closed: closed) { Task { await navigator.panes.undo() } }
            }
        }
        .padding(.top, insets.top)
    }

    @ViewBuilder
    private func pageBody(_ page: TabPage, active: Bool, visible: Bool) -> some View {
        if let info = tab.info(page) {
            paneBody(for: info, active: active, visible: visible)
        } else {
            InfoPage(
                worktree: worktree,
                chat: tab.detailed(latest: navigator.panes.shown.panes(of: tab)).map {
                    phone.chat($0)
                },
                insets: insets,
                header: chrome,
                follows: active && chrome == 1
            )
            .reading(as: tab.session(shownPane), of: terminals)
        }
    }

    @ViewBuilder
    private func paneBody(for info: PaneInfo, active: Bool, visible: Bool) -> some View {
        if let handle = info.terminal {
            let key = TerminalKey(host: tab.host, terminal: handle)
            let session = terminals.session(for: key)
            TerminalSplitPane(
                info: info,
                session: session,
                terminals: terminals,
                focus: focus,
                insets: insets,
                focused: chrome == 1,
                fontSize: fontSize,
                active: active,
                visible: visible
            )
        } else if let thread = info.chat {
            let key = ChatKey(host: tab.host, thread: thread)
            ChatSplitPane(
                pane: info.pane,
                tab: chatTab(for: key),
                focus: focus,
                insets: insets,
                chrome: chrome,
                follows: follows,
                active: active
            )
        } else {
            PaneCard(info: info)
                .padding(.top, insets.top)
                .safeAreaInset(edge: .bottom, spacing: 0) {
                    Color.clear
                        .frame(height: PaneStrip.height)
                        .allowsHitTesting(false)
                        .padding(.bottom, Metrics.Page.plusBottom + insets.bottom)
                }
        }
    }

    /// Opens a new session of `kind` in `worktree` right after the pane shown, before the info.
    private func add(_ kind: SessionKind, in worktree: Worktree) {
        Task { await navigator.panes.add(kind, beside: shownPane, of: tab, in: worktree) }
    }

    private func chatTab(for key: ChatKey) -> ChatTab {
        if let primaryChat, primaryChat.session.key == key { return primaryChat }
        if let cached = chatTabs[key] { return cached }
        return ChatTab(phone: phone, session: phone.chat(key))
    }

    private func syncChatTabs() {
        let wanted = Set(tab.panes.compactMap(\.chat).map { ChatKey(host: tab.host, thread: $0) })
        for key in wanted where chatTabs[key] == nil && primaryChat?.session.key != key {
            chatTabs[key] = ChatTab(phone: phone, session: phone.chat(key))
        }
        for gone in Set(chatTabs.keys).subtracting(wanted) {
            chatTabs.removeValue(forKey: gone)
        }
        focus.prune(keeping: Set(tab.panes.map(\.pane)))
    }

    /// The page shown, as a touch on the strip changes it.
    private var selectedPage: Binding<TabPage> {
        Binding(
            get: { current },
            set: { next in
                if next != current {
                    focus.transition(to: next, in: focusContext, phase: .preparing)
                }
                navigator.panes.show(next, of: tab)
            }
        )
    }
}

/// Reports the tallest mounted chat composer height through `ComposerRoom` in an isolated leaf
/// view so typing multiline drafts never invalidates `TabPanes` or sibling panes.
private struct ComposerRoomBridge: View {
    let focus: PaneFocus

    var body: some View {
        Color.clear
            .preference(key: ComposerRoom.self, value: focus.composerHeights.values.max() ?? 0)
    }
}

/// One chat pane inside `TabPanes`: isolates `focus.focusedChat` reads to this pane's hosted view
/// controller so chat focus handoffs never invalidate `TabPanes` or sibling panes.
private struct ChatSplitPane: View {
    let pane: UInt64
    let tab: ChatTab
    let focus: PaneFocus
    let insets: EdgeInsets
    let chrome: CGFloat
    let follows: Bool
    let active: Bool

    var body: some View {
        ChatPage(
            tab: tab,
            insets: insets,
            composer: chrome,
            follows: follows,
            active: active,
            keyboardFocus: Binding(
                get: { focus.focusedChat == pane },
                set: { focus.setChatKeyboard(pane, up: $0) }
            ),
            onComposerHeight: { focus.setComposerHeight($0, for: pane) }
        )
    }
}

/// One terminal pane inside `TabPanes`: isolates `session.background` and keyboard-state reads to
/// this pane so background or keyboard updates never invalidate `TabPanes` or sibling panes, while
/// reserving bottom room for the floating `SharedPaneBar` and `SharedKeyBar`.
private struct TerminalSplitPane: View {
    let info: PaneInfo
    let session: TerminalSession
    let terminals: PaneTerminals
    let focus: PaneFocus
    let insets: EdgeInsets
    let focused: Bool
    let fontSize: Double
    let active: Bool
    let visible: Bool

    var body: some View {
        let background = session.background ?? .terminalGround
        let bottomReserve = SharedPaneBar.bottomOffset(
            for: info,
            insetBottom: insets.bottom,
            keyboardUp: focus.keyboardUp(with: terminals.input),
            composerHeight: nil
        )
        PaneView(
            session: session,
            input: terminals.input,
            name: info.title,
            fontSize: fontSize,
            active: active,
            focused: focused,
            visible: visible
        )
        .padding(.top, insets.top)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            Color.clear
                .frame(height: PaneStrip.height + bottomReserve)
                .allowsHitTesting(false)
        }
        .background(background.color)
        .environment(\.colorScheme, background.isDark ? .dark : .light)
    }
}
