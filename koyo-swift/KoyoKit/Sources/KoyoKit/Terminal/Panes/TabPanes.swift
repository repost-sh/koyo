import KoyoPhone
import KoyoWire
import SwiftUI

/// A tab of a Mac's layout shown up close, whether opened from a terminal or from a chat: all
/// terminal and chat panes stay mounted and live inside one persistent `PaneNavigator`, so swiping
/// between split panes slides GPU surfaces and chat timelines at 120fps under a single persistent
/// `SharedPaneBar`, `SharedKeyBar`, and top-right `LayoutMap`, while keeping an open soft keyboard
/// seamlessly focused across terminal and chat panes.
struct TabPanes: View {
    let tab: MacTab
    let worktree: Worktree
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

    private var host: DeviceKey { worktree.host }

    private var focusContext: PaneFocus.Context {
        PaneFocus.Context(tab: tab, host: host, terminals: terminals, upClose: chrome == 1)
    }

    var body: some View {
        @Bindable var terminals = terminals
        @Bindable var panes = navigator.panes
        let current = navigator.panes.shown.shown(in: tab)
        let stripHeight = PaneStrip.height(for: tab.panes.count)
        let insetBottom = insets.bottom
        let context = focusContext
        let toolbarSession =
            tab.info(current)?.terminal.map {
                terminals.session(for: TerminalKey(host: host, terminal: $0))
            } ?? terminals.activeSession
        PaneNavigator(
            layout: tab.layout,
            current: navigator.panes.shownPane(of: tab),
            mapTopInset: insets.top + 8,
            barOffset: { [tab, terminals, focus] pane in
                guard let info = tab.info(pane) else {
                    return insetBottom + Metrics.Page.plusBottom
                }
                return SharedPaneBar.bottomOffset(
                    for: info,
                    insetBottom: insetBottom,
                    keyboardUp: focus.keyboardUp(with: terminals.input),
                    composerHeight: focus.composerHeights[pane]
                )
            },
            toolbarOffset: { [tab, terminals, focus] pane in
                guard let info = tab.info(pane) else { return nil }
                return SharedKeyBar.bottomOffset(
                    for: info,
                    insetBottom: insetBottom,
                    keyboardUp: focus.keyboardUp(with: terminals.input)
                )
            },
            onSwiping: { [phone] in $0 ? phone.holdCards() : phone.letCardsGo() },
            onLanded: { [focus] in focus.transition(to: $0, in: context, phase: .landed) }
        ) { scroll in
            SharedPaneBar(
                tab: tab,
                host: host,
                current: selectedPane,
                scroll: scroll,
                terminals: terminals,
                chrome: chrome,
                split: splitPane
            )
        } toolbar: {
            SharedKeyBar(
                session: toolbarSession,
                terminals: terminals,
                keys: keys,
                chrome: chrome
            )
        } content: { shownPane, visible in
            if let info = tab.info(shownPane) {
                paneBody(
                    for: info,
                    active: shownPane == current,
                    visible: visible,
                    stripHeight: stripHeight
                )
                .environment(\.liveAnimations, liveAnimations && visible)
                .id(shownPane)
            }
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
            terminals.syncWatchers(for: tab, host: host)
            syncChatTabs()
            focus.activateInitial(current, in: tab, host: host, terminals: terminals)
        }
        .onChange(of: tab.panes) { _, _ in
            terminals.syncWatchers(for: tab, host: host)
            syncChatTabs()
        }
        .onChange(of: current) { _, now in
            if focus.lastPane != now {
                focus.transition(to: now, in: focusContext, phase: .preparing)
            }
        }
        .onChange(of: chrome == 1) { _, upClose in
            if !upClose { focus.clearChatFocus() }
        }
    }

    private func topBanners(current: UInt64) -> some View {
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
    private func paneBody(
        for info: PaneInfo,
        active: Bool,
        visible: Bool,
        stripHeight: CGFloat
    ) -> some View {
        let spacer = Color.clear.frame(height: stripHeight).allowsHitTesting(false)
        if let handle = info.terminal {
            let key = TerminalKey(host: host, terminal: handle)
            let session = terminals.session(for: key)
            TerminalSplitPane(
                info: info,
                session: session,
                terminals: terminals,
                focus: focus,
                insets: insets,
                focused: chrome == 1,
                fontSize: fontSize,
                stripHeight: stripHeight,
                active: active,
                visible: visible
            )
        } else if let thread = info.chat {
            let key = ChatKey(host: host, thread: thread)
            ChatSplitPane(
                pane: info.pane,
                tab: chatTab(for: key),
                focus: focus,
                insets: insets,
                chrome: chrome,
                follows: follows,
                active: active
            ) {
                spacer
            }
        } else {
            PaneCard(info: info)
                .padding(.top, insets.top)
                .safeAreaInset(edge: .bottom, spacing: 0) {
                    spacer
                        .padding(.bottom, Metrics.Page.plusBottom + insets.bottom)
                }
        }
    }

    private func splitPane(_ kind: SessionKind) {
        let shown = navigator.panes.shown.shown(in: tab)
        Task { await navigator.panes.split(shown, of: tab, with: kind, in: worktree) }
    }

    private func chatTab(for key: ChatKey) -> ChatTab {
        if let primaryChat, primaryChat.session.key == key { return primaryChat }
        if let cached = chatTabs[key] { return cached }
        return ChatTab(session: phone.chat(key))
    }

    private func syncChatTabs() {
        let wanted = Set(tab.panes.compactMap(\.chat).map { ChatKey(host: host, thread: $0) })
        for key in wanted where chatTabs[key] == nil && primaryChat?.session.key != key {
            chatTabs[key] = ChatTab(session: phone.chat(key))
        }
        for gone in Set(chatTabs.keys).subtracting(wanted) {
            chatTabs.removeValue(forKey: gone)
        }
        focus.prune(keeping: Set(tab.panes.map(\.pane)))
    }

    private var selectedPane: Binding<UInt64> {
        Binding(
            get: { navigator.panes.shown.shown(in: tab) },
            set: { next in
                let previous = navigator.panes.shown.shown(in: tab)
                if next != previous {
                    focus.transition(to: next, in: focusContext, phase: .preparing)
                }
                navigator.panes.show(next, of: tab.key)
            }
        )
    }
}

extension PaneKeeper {
    /// The pane shown of `tab`, which a swipe and the strip change.
    func shownPane(of tab: MacTab) -> Binding<UInt64> {
        Binding(get: { self.shown.shown(in: tab) }, set: { self.show($0, of: tab.key) })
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
private struct ChatSplitPane<PaneBar: View>: View {
    let pane: UInt64
    let tab: ChatTab
    let focus: PaneFocus
    let insets: EdgeInsets
    let chrome: CGFloat
    let follows: Bool
    let active: Bool
    @ViewBuilder let paneBar: () -> PaneBar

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
            onComposerHeight: { focus.setComposerHeight($0, for: pane) },
            paneBar: paneBar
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
    let stripHeight: CGFloat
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
                .frame(height: stripHeight + bottomReserve)
                .allowsHitTesting(false)
        }
        .background(background.color)
        .environment(\.colorScheme, background.isDark ? .dark : .light)
    }
}
