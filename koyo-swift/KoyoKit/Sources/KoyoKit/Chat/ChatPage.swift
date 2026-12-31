import KoyoPhone
import KoyoWire
import SwiftUI

/// A chat's page, a page of its session's screen as a terminal's is (`SessionScreen`), the whole
/// screen (`docs/chat.md` 5): its timeline as the core lays it out, newest at the bottom, scrolling
/// under the screen's floating header and the system's soft blur at its top and bottom edges;
/// `insets` the header's bottom and what it keeps clear at its bottom edge, the keyboard while
/// it's up; and over its bottom edge the composer, which sends text, photos and files and stops a
/// turn, and rides on the panel it opens in the keyboard's place, the chat going up with it. It
/// opens at its end and keeps it in sight as rows come and grow and as what's over its bottom
/// changes, while the person is there; scrolled away, it stays where they left it, and a round
/// glass button over the timeline just above the composer, which takes no room of the composer's
/// bar, takes it back to its end. A touch on the chat lets the keyboard or the panel go, and a drag
/// down it the keyboard. While its host is called again the home's pill says so over the chat, and
/// while it's out of reach a line does, and nothing is sent, what's written staying, as the Mac
/// keeps a draft. It follows its chat while it shows; what the chat's
/// agent offers the composer is asked for once the agent is known, and again as the agent changes.
struct ChatPage: View {
    @Environment(\.palette) private var palette
    let tab: ChatTab
    let insets: EdgeInsets
    var active = true
    var keyboardFocus: Binding<Bool>?
    var onComposer: (ComposerRoom) -> Void = { _ in }
    @Environment(Phone.self) private var phone
    @Environment(Navigator.self) private var navigator: Navigator?
    @Environment(\.dismiss) private var dismiss
    /// Whether the prompt has the keyboard.
    @FocusState private var keyboard: Bool
    /// The panel the composer opens in the keyboard's place, and how tall the keyboard stood last.
    @State private var panel = ComposerPanel()
    @KeyboardHeight private var keyboardHeight
    @State private var composerHeight: CGFloat = 0
    /// Whether the timeline shows its end, as it does while its rows are no taller than the room
    /// for them.
    @State private var atEnd = true
    /// Incremented to ask the timeline to scroll back to its end when the person taps `toEnd`.
    @State private var scrollToEndTick = 0

    /// The chat's host, as the pool lists it.
    private var host: Device? { phone.device(tab.session.key.host) }

    /// What there is to say of the connection to the chat's host.
    private var connection: Connection? {
        host.flatMap { phone.connection(to: [$0], calling: $0.state == .reconnecting ? [$0] : nil) }
    }

    var body: some View {
        let session = tab.session
        let hostLine = host.flatMap(Words.hostLine)
        ChatTimeline(
            session: session,
            atEnd: $atEnd,
            scrollToEndTick: scrollToEndTick,
            keyboard: $keyboard,
            panel: panel
        )
        .overlay(alignment: .bottom) {
            VStack {
                if !atEnd {
                    toEnd.padding(.bottom, Metrics.Chat.toEndGap)
                }
            }
            .animation(.snappy, value: atEnd)
        }
        .headerShade(height: insets.top, ground: palette.chat)
        .safeAreaInset(edge: .top, spacing: 0) {
            VStack(spacing: 0) {
                Color.clear.frame(height: insets.top)
                if let hostLine {
                    HostLine(words: hostLine)
                        .accessibilityIdentifier("chat-link")
                }
            }
        }
        .safeAreaBar(edge: .bottom, spacing: 0) {
            VStack(spacing: 6) {
                Color.clear
                    .frame(height: PaneStrip.height)
                    .allowsHitTesting(false)
                if session.thread?.parent != nil {
                    SubagentBar(session: session) {
                        if let navigator {
                            navigator.pop(session: .chat(session.key))
                        } else {
                            dismiss()
                        }
                    }
                    .onGeometryChange(for: CGFloat.self, of: \.size.height) { height in
                        composerHeight = height
                    }
                } else {
                    Composer(
                        session: session,
                        provider: session.thread?.provider,
                        active: active,
                        typing: active && tab.made,
                        sends: host.map { $0.state == .connected } ?? true,
                        focused: $keyboard,
                        panel: panel,
                        keyboard: keyboardHeight,
                        onSend: scrollToEnd
                    )
                    .onGeometryChange(for: CGFloat.self, of: \.size.height) { height in
                        withAnimation(composerHeight > 0 ? Composer.grows : nil) {
                            composerHeight = height
                        }
                    }
                }
            }
        }
        .modifier(
            PanelRoom(
                panel: panel,
                bottom: insets.bottom,
                keyboard: keyboardHeight,
                height: composerHeight,
                onComposer: onComposer
            )
        )
        .onReceive(Keyboard.shown) { height in
            if keyboard { keyboardHeight = height }
        }
        .overlay(alignment: .top) {
            VStack(spacing: Metrics.Page.margin) {
                FailureBanner(failure: session.failure, host: host)
                ConnectionPill(connection: connection, ground: palette.chat)
            }
            .padding(.top, insets.top)
        }
        .background(palette.chat)
        .opensPictures(of: session)
        .readsPicturesAhead(of: session, while: active)
        .followChat(session)
        .readsChat(session, while: active)
        .task(id: session.thread?.provider) {
            await session.offer()
        }
        .onChange(of: active) { _, now in
            if now, tab.made {
                keyboard = true
            }
        }
        .onChange(
            of: keyboardFocus?.wrappedValue == true && active,
            initial: true
        ) { _, wants in
            if wants, !keyboard {
                keyboard = true
            }
        }
        .onChange(of: keyboard) { _, now in
            if now, tab.made { tab.made = false }
            if let keyboardFocus, keyboardFocus.wrappedValue != now {
                keyboardFocus.wrappedValue = now
            }
        }
    }

    private func scrollToEnd() {
        atEnd = true
        scrollToEndTick += 1
    }

    /// The round glass button over the composer that takes the timeline back to its end.
    private var toEnd: some View {
        Button(action: scrollToEnd) {
            Image(systemName: "arrow.down")
                .font(.body.weight(.semibold))
                .glassCircle(side: Metrics.Chat.toEnd)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Words.scrollToEnd)
        .accessibilityIdentifier("scroll-to-end")
        .transition(.scale.combined(with: .opacity))
    }
}

/// Keeps clear at the page's bottom, under the composer, what its page keeps clear, `bottom`, and
/// the panel while it's further up (`ComposerPanel.room`), so the composer rides on it and the chat
/// over it goes up; and says the room the composer, `height` tall, takes with it, each frame of the
/// way as it grows and shrinks and the panel moves, for what stands on it to go along. In a
/// modifier of its own, so the page isn't drawn again each frame either moves.
private struct PanelRoom: ViewModifier, Animatable {
    let panel: ComposerPanel
    let bottom: CGFloat
    let keyboard: CGFloat
    var height: CGFloat
    let onComposer: (ComposerRoom) -> Void

    nonisolated var animatableData: CGFloat {
        get { height }
        set { height = newValue }
    }

    func body(content: Content) -> some View {
        let room = ComposerRoom(height: height, panel: panel.room(within: keyboard))
        content
            .safeAreaPadding(.bottom, room.foot(over: bottom))
            .onChange(of: room, initial: true) { _, room in onComposer(room) }
    }
}

extension View {
    /// Follows `session` while mounted, leaving it as it's removed or another takes its place.
    func followChat(_ session: ChatSession) -> some View {
        modifier(FollowChat(session: session))
    }
}

private struct FollowChat: ViewModifier {
    let session: ChatSession
    @State private var followed: ChatSession?

    func body(content: Content) -> some View {
        content
            .onAppear { sync(to: session) }
            .onChange(of: session.key) { _, _ in sync(to: session) }
            .onDisappear { sync(to: nil) }
    }

    private func sync(to target: ChatSession?) {
        guard followed !== target else { return }
        let previous = followed
        followed = target
        target?.open()
        previous?.leave()
    }
}

/// A chat's timeline, deferred until rows exist so `.defaultScrollAnchor(.bottom, for:
/// .initialOffset)` mounts against a populated `VStack` whose exact row heights are known on the
/// first layout pass (avoiding `LazyVStack` bottom-anchor estimation overshoot that culls all
/// visible rows to a blank screen on cold open and follow-up messages), while
/// `.defaultScrollAnchor(..., for: .sizeChanges)` pins the bottom through streaming growth and
/// keyboard inset changes. Kept in its own view so `ChatPage` and its `Composer` don't redraw when
/// `session.rows` changes.
private struct ChatTimeline: View {
    private static let end = "chat-timeline-end"
    /// Bounds for the height-budgeted initial tail window rendered in the exact `VStack` on open:
    /// keeps long-essay chats light (~6 rows, ~2 screens) while mounting enough short rows (~18)
    /// to fill the screen completely on frame 0.
    private static let minInitialRows = 6
    private static let maxInitialRows = 18
    private static let initialHeightBudget: CGFloat = 1400
    /// Earlier rows revealed each time the person scrolls near the top of the mounted window.
    private static let pageStep = 24

    let session: ChatSession
    @Binding var atEnd: Bool
    let scrollToEndTick: Int
    let keyboard: FocusState<Bool>.Binding
    let panel: ComposerPanel
    @State private var scrolling = false
    /// Shown only when a cold open takes long enough that the user would otherwise see a blank
    /// page.
    @State private var showLoading = false
    @State private var visibleRows: Int?
    @State private var expandingAnchor: RowID?

    /// In a stack, which stays as the timeline is made anew for the chat's first message, so the
    /// composer over it keeps the keyboard.
    var body: some View {
        ZStack { timeline }
    }

    @ViewBuilder private var timeline: some View {
        if session.rows.isEmpty {
            let loading = session.thread == nil && session.failure == nil
            ZStack {
                Color.clear
                if showLoading, loading {
                    ProgressView()
                }
            }
            .contentShape(.rect)
            .onTapGesture { dismissKeyboard() }
            .task(id: loading) {
                showLoading = false
                guard loading else { return }
                try? await Task.sleep(for: .milliseconds(150))
                if !Task.isCancelled {
                    showLoading = true
                }
            }
            .accessibilityIdentifier("chat-timeline")
        } else {
            let total = session.rows.count
            let limit = visibleRows ?? Self.initialCount(for: session.rows)
            let shownCount = min(total, limit)
            let shown = session.rows.suffix(shownCount)
            let hidden = total - shownCount
            ScrollViewReader { proxy in
                ScrollView {
                    VStack(alignment: .leading, spacing: 0) {
                        ForEach(shown) { row in
                            RowView(row: row, session: session)
                                .id(row.id)
                        }
                        Color.clear
                            .frame(height: 1)
                            .id(Self.end)
                    }
                    .padding(.horizontal, Metrics.Chat.timelineHorizontal)
                    .padding(.top, Metrics.Chat.timelineVertical)
                }
                .defaultScrollAnchor(.bottom, for: .initialOffset)
                .defaultScrollAnchor(.bottom, for: .alignment)
                .defaultScrollAnchor(atEnd ? .bottom : nil, for: .sizeChanges)
                .onScrollPhaseChange { _, phase in
                    scrolling = phase == .interacting || phase == .decelerating
                }
                .onScrollGeometryChange(for: TimelineEnd.self, of: TimelineEnd.init) {
                    before,
                    now in
                    if scrolling {
                        atEnd = now.shown
                    } else if now.height == before.height, now.insetBottom == before.insetBottom,
                        now.shown
                    {
                        atEnd = true
                    }
                    if hidden > 0, expandingAnchor == nil,
                        (scrolling && now.nearTop) || now.underfilled,
                        let anchor = shown.first?.id
                    {
                        expandingAnchor = anchor
                        visibleRows = min(total, limit + Self.pageStep)
                    }
                }
                .onChange(of: visibleRows) { _, _ in
                    guard let anchor = expandingAnchor else { return }
                    expandingAnchor = nil
                    withTransaction(\.disablesAnimations, true) {
                        proxy.scrollTo(anchor, anchor: .top)
                    }
                    prewarmEarlier(before: total - min(total, visibleRows ?? limit))
                }
                .onChange(of: session.rows.count) { before, now in
                    if before == 0, now > 0 {
                        visibleRows = nil
                    } else if now > before, let current = visibleRows {
                        visibleRows = current + (now - before)
                    }
                }
                .onChange(of: session.key) { _, _ in
                    visibleRows = nil
                    expandingAnchor = nil
                }
                .onChange(of: session.rows.last?.id) { _, _ in
                    pinToEnd(proxy)
                }
                .onChange(of: scrollToEndTick) { _, _ in
                    withAnimation(.snappy) {
                        proxy.scrollTo(Self.end, anchor: .bottom)
                    }
                }
                .onAppear {
                    prewarmEarlier(before: hidden)
                }
                .scrollDismissesKeyboard(.interactively)
                .simultaneousGesture(
                    TapGesture().onEnded { dismissKeyboard() }
                )
                .scrollEdgeEffectHidden(true, for: .top)
                .scrollEdgeEffectHidden(false, for: .bottom)
                .scrollEdgeEffectStyle(.soft, for: .bottom)
                .accessibilityIdentifier("chat-timeline")
            }
        }
    }

    /// Pre-parses markdown for the next page of earlier rows off `@MainActor` so scrolling up hits
    /// `MarkdownCache`.
    private func prewarmEarlier(before hidden: Int) {
        guard hidden > 0 else { return }
        let start = max(0, hidden - Self.pageStep)
        let texts = session.rows[start..<hidden].compactMap(\.shows.answerText)
        MarkdownCache.shared.prewarm(texts)
    }

    private func pinToEnd(_ proxy: ScrollViewProxy) {
        guard !scrolling, atEnd else { return }
        proxy.scrollTo(Self.end, anchor: .bottom)
    }

    /// Chooses an O(1) height-budgeted tail row count so long markdown answers mount lightly on
    /// frame 0 while short-message chats still fill the viewport completely.
    private static func initialCount(for rows: [ChatRow]) -> Int {
        guard !rows.isEmpty else { return minInitialRows }
        var count = 0
        var height: CGFloat = 0
        for row in rows.reversed() {
            count += 1
            height += estimatedHeight(of: row)
            if count >= maxInitialRows || (count >= minInitialRows && height >= initialHeightBudget)
            {
                break
            }
        }
        return max(minInitialRows, count)
    }

    private static func estimatedHeight(of row: ChatRow) -> CGFloat {
        switch row.shows {
        case .answer(let item, _):
            if case .assistantText(let text, _) = item.body {
                return max(64, CGFloat(text.utf8.count) * 0.42)
            }
            return 64
        case .user(let item, _):
            if case .userMessage(let text, _) = item.body {
                return max(52, CGFloat(text.utf8.count) * 0.45)
            }
            return 52
        case .files, .request:
            return 96
        default:
            return 40
        }
    }

    /// Lets go what stands in the page's bottom for the composer, the keyboard or its panel.
    private func dismissKeyboard() {
        panel.close()
        if keyboard.wrappedValue {
            keyboard.wrappedValue = false
            Keyboard.dismiss()
        }
    }
}

/// How tall a chat's timeline's rows stand, how much bottom inset (composer + keyboard) covers it,
/// whether it shows their end over what's at its bottom edge, and whether the viewport is near the
/// top of the currently mounted window or shorter than the container.
private struct TimelineEnd: Equatable {
    let height: CGFloat
    let insetBottom: CGFloat
    let shown: Bool
    let nearTop: Bool
    let underfilled: Bool

    nonisolated init(_ geometry: ScrollGeometry) {
        height = geometry.contentSize.height
        insetBottom = geometry.contentInsets.bottom
        let visible = geometry.visibleRect.maxY - insetBottom
        shown = visible >= height - Metrics.Chat.toEndReach
        nearTop =
            geometry.contentSize.height > geometry.containerSize.height
            && geometry.contentOffset.y < 320
        underfilled =
            geometry.containerSize.height > 0
            && geometry.contentSize.height < geometry.containerSize.height
    }
}
