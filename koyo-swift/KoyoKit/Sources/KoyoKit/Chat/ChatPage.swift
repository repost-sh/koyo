import KoyoPhone
import KoyoWire
import SwiftUI

/// A chat's page, a page of the zoom space as a terminal's is (`TabSpace`), the whole screen
/// (`docs/chat.md` 5): its timeline as the core lays it out, newest at the bottom, scrolling
/// under the space's floating header and the system's soft blur at its top and bottom edges;
/// `insets` the header's bottom and what it keeps clear at its bottom edge, the keyboard while
/// it's up; and over its bottom edge the composer, which sends text, photos and files, stops a
/// turn, and answers what the agent asks in its rows. It opens at its end and keeps it in sight
/// as rows come and grow and as what's over its bottom changes, while the person is there;
/// scrolled away, it stays where they left it, and a round glass button over the timeline just
/// above the composer, which takes no room of the composer's bar, takes it back to its end. A
/// touch on the chat, or a drag down it, lets the keyboard go. While its host isn't connected a
/// line says so and nothing is sent, what's written staying, as the Mac keeps a draft. It follows
/// its chat while it shows and `follows`, and keeps what it shows while it doesn't. The same page
/// is its card in the overview, shrunk, its composer showing `composer` of itself, fading as it
/// zooms out and gone on a card, where it still takes its room, so the rows stand where they
/// stand on the page and nothing reflows as it zooms; a card, its composer gone, keeps its newest
/// rows at its bottom as they come, and the button back to the end goes with the composer; what
/// the chat's agent offers the composer is asked for once the composer shows and the agent is
/// known, and again as the agent changes.
struct ChatPage<PaneBar: View>: View {
    let tab: ChatTab
    let insets: EdgeInsets
    let composer: CGFloat
    let follows: Bool
    var active = true
    var keyboardFocus: Binding<Bool>?
    var onComposerHeight: (CGFloat) -> Void = { _ in }
    @ViewBuilder let paneBar: () -> PaneBar
    @Environment(Phone.self) private var phone
    @Environment(\.liveAnimations) private var liveAnimations
    /// Whether the prompt has the keyboard.
    @FocusState private var keyboard: Bool
    /// Whether the timeline shows its end, as it does while its rows are no taller than the room
    /// for them.
    @State private var atEnd = true
    /// Incremented to ask the timeline to scroll back to its end when the person taps `toEnd`.
    @State private var scrollToEndTick = 0
    /// How tall the composer's bar stands, which a chat's card leaves under its newest rows
    /// (`ComposerRoom`).
    @State private var composerHeight: CGFloat = 0

    init(
        tab: ChatTab,
        insets: EdgeInsets,
        composer: CGFloat,
        follows: Bool,
        active: Bool = true,
        keyboardFocus: Binding<Bool>? = nil,
        onComposerHeight: @escaping (CGFloat) -> Void = { _ in },
        @ViewBuilder paneBar: @escaping () -> PaneBar
    ) {
        self.tab = tab
        self.insets = insets
        self.composer = composer
        self.follows = follows
        self.active = active
        self.keyboardFocus = keyboardFocus
        self.onComposerHeight = onComposerHeight
        self.paneBar = paneBar
    }

    /// What the line over the chat says while its host isn't connected; nil while it's
    /// connected, or the pool doesn't list it.
    private var hostLine: (words: String, calling: Bool)? {
        phone.device(tab.session.key.host).flatMap(Words.hostLine)
    }

    var body: some View {
        let session = tab.session
        ChatTimeline(
            session: session,
            composer: composer,
            atEnd: $atEnd,
            scrollToEndTick: scrollToEndTick,
            keyboard: $keyboard
        )
        .overlay(alignment: .bottom) {
            VStack {
                if !atEnd, composer == 1 {
                    toEnd.padding(.bottom, Metrics.Chat.toEndGap)
                }
            }
            .animation(.snappy, value: atEnd)
        }
        .overlay(alignment: .top) {
            if composer > 0, insets.top > 0 {
                ZStack(alignment: .top) {
                    HeaderEdgeBlur(height: insets.top)
                        .ignoresSafeArea()
                    LinearGradient(
                        stops: headerFadeStops,
                        startPoint: .top,
                        endPoint: .bottom
                    )
                    .frame(height: insets.top)
                    .ignoresSafeArea(edges: .top)
                }
                .allowsHitTesting(false)
                .opacity(composer)
                .animation(.easeOut(duration: 0.2), value: composer)
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) {
            VStack(spacing: 0) {
                Color.clear.frame(height: insets.top)
                if let hostLine {
                    HostLine(words: hostLine.words, calling: hostLine.calling)
                        .accessibilityIdentifier("chat-link")
                }
            }
        }
        .safeAreaBar(edge: .bottom, spacing: 0) {
            VStack(spacing: 6) {
                if composer == 1 {
                    paneBar()
                }
                Composer(
                    session: session,
                    provider: session.thread?.provider,
                    typing: composer == 1 && active && tab.made,
                    sends: hostLine == nil,
                    focused: $keyboard,
                    onSend: scrollToEnd
                )
                .environment(\.liveAnimations, liveAnimations && composer > 0)
                .onGeometryChange(for: CGFloat.self, of: \.size.height) { height in
                    onComposerHeight(height)
                }
            }
            .opacity(composer)
            .animation(.easeOut(duration: 0.2), value: composer)
            .disabled(composer < 1)
            .allowsHitTesting(composer == 1)
            .onGeometryChange(for: CGFloat.self, of: \.size.height) { composerHeight = $0 }
        }
        .preference(key: ComposerRoom.self, value: composerHeight)
        .safeAreaPadding(.bottom, insets.bottom)
        .overlay(alignment: .top) {
            FailureBanner(failure: session.failure, host: phone.device(session.key.host))
                .padding(.top, insets.top)
        }
        .background(Palette.chat)
        .followChat(session, when: follows)
        .readsChat(session, while: composer == 1 && active)
        .task(id: session.thread?.provider) {
            if composer > 0 { await session.offer() }
        }
        .onChange(of: composer > 0) { _, shows in
            if shows, session.catalog == nil { Task { await session.offer() } }
        }
        .onChange(of: composer == 1) { _, upClose in
            if upClose, active, tab.made {
                keyboard = true
            } else if !upClose {
                keyboard = false
            }
        }
        .onChange(of: active) { _, now in
            if now, composer == 1, tab.made {
                keyboard = true
            }
        }
        .onChange(
            of: keyboardFocus?.wrappedValue == true && active && composer == 1,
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

/// Canvas-matched fade behind the chat header, bounded to `0 .. insets.top` so text behind the
/// navigation title stays legible with zero spill under the header.
private let headerFadeStops: [Gradient.Stop] = [
    .init(color: Palette.chat.opacity(0.85), location: 0.0),
    .init(color: Palette.chat.opacity(0.72), location: 0.68),
    .init(color: Palette.chat.opacity(0.42), location: 0.86),
    .init(color: .clear, location: 1.0),
]

extension ChatPage where PaneBar == EmptyView {
    init(tab: ChatTab, insets: EdgeInsets, composer: CGFloat, follows: Bool, active: Bool = true) {
        self.init(tab: tab, insets: insets, composer: composer, follows: follows, active: active) {
            EmptyView()
        }
    }
}

extension View {
    /// Follows `session` while mounted and `follows` is true, leaving when toggled off or removed.
    func followChat(_ session: ChatSession, when follows: Bool) -> some View {
        modifier(FollowChat(session: session, follows: follows))
    }
}

private struct FollowChat: ViewModifier {
    let session: ChatSession
    let follows: Bool
    @State private var followed: ChatSession?

    private var target: ChatSession? { follows ? session : nil }

    func body(content: Content) -> some View {
        content
            .onAppear { sync(to: target) }
            .onChange(of: target?.key) { _, _ in sync(to: target) }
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

/// A chat's timeline, deferred until rows exist so `.defaultScrollAnchor(.bottom, for: .initialOffset)`
/// mounts against a populated `VStack` whose exact row heights are known on the first layout pass
/// (avoiding `LazyVStack` bottom-anchor estimation overshoot that culls all visible rows to a blank
/// screen on cold open and follow-up messages), while `.defaultScrollAnchor(..., for: .sizeChanges)`
/// pins the bottom through streaming growth and keyboard inset changes. Kept in its own view so
/// `ChatPage` and its `Composer` don't redraw when `session.rows` changes.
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
    let composer: CGFloat
    @Binding var atEnd: Bool
    let scrollToEndTick: Int
    let keyboard: FocusState<Bool>.Binding
    @State private var scrolling = false
    /// Shown only when a cold open takes long enough that the user would otherwise see a blank page.
    @State private var showLoading = false
    @State private var visibleRows: Int?
    @State private var expandingAnchor: RowID?

    var body: some View {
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
                .defaultScrollAnchor(atEnd || composer < 1 ? .bottom : nil, for: .sizeChanges)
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
        guard !scrolling, atEnd || composer < 1 else { return }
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
        case .answer(let item):
            if case .assistantText(let text) = item.body {
                return max(64, CGFloat(text.utf8.count) * 0.42)
            }
            return 64
        case .user(let item):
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

    private func dismissKeyboard() {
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
