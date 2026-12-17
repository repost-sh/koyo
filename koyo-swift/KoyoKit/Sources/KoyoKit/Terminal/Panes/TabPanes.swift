import KoyoPhone
import KoyoWire
import SwiftUI

/// A tab of a Mac's layout shown up close, whether opened from a terminal or from a chat: all
/// terminal and chat panes stay mounted and live inside one persistent `PaneNavigator`, so swiping
/// between split panes slides GPU surfaces and chat timelines at 120fps with the top-right
/// `LayoutMap` and shared `PaneStrip`.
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
    @Environment(Navigator.self) private var navigator
    @Environment(Phone.self) private var phone
    @Environment(\.liveAnimations) private var liveAnimations

    private var host: DeviceKey { worktree.host }

    var body: some View {
        @Bindable var terminals = terminals
        @Bindable var panes = navigator.panes
        let current = navigator.panes.shown.shown(in: tab)
        let shownKeys = KeyBarKeys(stored: keys).shown
        PaneNavigator(
            layout: tab.layout,
            current: navigator.panes.shownPane(of: tab),
            mapTopInset: insets.top + 8,
            onSwiping: { $0 ? phone.holdCards() : phone.letCardsGo() }
        ) { shownPane, visible in
            if let info = tab.info(shownPane) {
                paneBody(
                    for: info,
                    active: shownPane == current,
                    visible: visible,
                    shownKeys: shownKeys
                )
                .environment(\.liveAnimations, liveAnimations && visible)
                .id(shownPane)
            }
        }
        .overlay(alignment: .top) {
            VStack(spacing: 8) {
                if let activeTerminal = terminals.activeSession,
                    tab.info(current)?.terminal != nil
                {
                    FailureBanner(
                        failure: activeTerminal.failure,
                        host: phone.device(activeTerminal.key.host)
                    )
                }
                if let failed = panes.failure {
                    FailureBanner(failure: failed.said, host: phone.device(failed.mac))
                }
                if let closed = panes.closed {
                    PaneClosedToast(closed: closed) { Task { await panes.undo() } }
                }
            }
            .padding(.top, insets.top)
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
            activate(current)
        }
        .onChange(of: tab.panes) { _, _ in
            terminals.syncWatchers(for: tab, host: host)
            syncChatTabs()
        }
        .onChange(of: current) { _, now in
            activate(now)
        }
    }

    @ViewBuilder
    private func paneBody(
        for info: PaneInfo,
        active: Bool,
        visible: Bool,
        shownKeys: [AccessoryKey]
    ) -> some View {
        if let handle = info.terminal {
            let key = TerminalKey(host: host, terminal: handle)
            let session = terminals.session(for: key)
            TerminalSplitPane(
                info: info,
                session: session,
                terminals: terminals,
                insets: insets,
                chrome: chrome,
                fontSize: fontSize,
                shownKeys: shownKeys,
                active: active,
                visible: visible
            ) {
                paneStrip
            }
        } else if let thread = info.chat {
            let key = ChatKey(host: host, thread: thread)
            ChatPage(
                tab: chatTab(for: key),
                insets: insets,
                composer: chrome,
                follows: follows,
                active: active
            ) {
                paneStrip
            }
        } else {
            PaneCard(info: info)
                .padding(.top, insets.top)
                .safeAreaInset(edge: .bottom, spacing: 0) {
                    paneStrip
                        .opacity(chrome)
                        .padding(.bottom, Metrics.Page.plusBottom + insets.bottom)
                }
        }
    }

    private var paneStrip: some View {
        PaneStrip(
            panes: tab.panes,
            host: host,
            current: navigator.panes.shownPane(of: tab)
        ) { kind in
            let shown = navigator.panes.shown.shown(in: tab)
            Task { await navigator.panes.split(shown, of: tab, with: kind, in: worktree) }
        }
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
    }

    private func activate(_ pane: UInt64) {
        if let handle = tab.info(pane)?.terminal {
            terminals.activate(TerminalKey(host: host, terminal: handle))
        } else {
            terminals.input.resignKeyboard()
        }
    }
}

extension PaneKeeper {
    /// The pane shown of `tab`, which a swipe and the strip change.
    func shownPane(of tab: MacTab) -> Binding<UInt64> {
        Binding(get: { self.shown.shown(in: tab) }, set: { self.show($0, of: tab.key) })
    }
}

/// One terminal pane inside `TabPanes`: isolates `session.background` reads to this pane so
/// terminal background updates never invalidate `TabPanes`, `PaneNavigator`, or sibling panes.
private struct TerminalSplitPane<Accessory: View>: View {
    let info: PaneInfo
    let session: TerminalSession
    let terminals: PaneTerminals
    let insets: EdgeInsets
    let chrome: CGFloat
    let fontSize: Double
    let shownKeys: [AccessoryKey]
    let active: Bool
    let visible: Bool
    @ViewBuilder let accessory: () -> Accessory

    var body: some View {
        let background = session.background ?? .terminalGround
        PaneView(
            session: session,
            input: terminals.input,
            name: info.title,
            fontSize: fontSize,
            active: active,
            visible: visible
        )
        .padding(.top, insets.top)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            TerminalBottomBar(
                input: terminals.input,
                keys: shownKeys,
                insets: insets,
                chrome: chrome,
                compose: { terminals.composing = true },
                accessory: accessory
            )
        }
        .background(background.color)
        .environment(\.colorScheme, background.isDark ? .dark : .light)
    }
}
