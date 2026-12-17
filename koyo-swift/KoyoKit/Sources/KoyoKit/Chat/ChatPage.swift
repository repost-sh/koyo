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
    @State private var following = false

    func body(content: Content) -> some View {
        content
            .onAppear { sync(follows) }
            .onChange(of: follows) { _, now in sync(now) }
            .onDisappear { sync(false) }
    }

    private func sync(_ now: Bool) {
        guard now != following else { return }
        following = now
        if now { session.open() } else { session.leave() }
    }
}

/// A chat's timeline, deferred until rows exist so `.defaultScrollAnchor(.bottom, for: .initialOffset)`
/// mounts against the loaded `LazyVStack` instead of an empty one, keeping cold opens O(visible)
/// while `.defaultScrollAnchor(..., for: .sizeChanges)` pins the bottom through streaming growth
/// and keyboard inset changes without calling `scrollTo` on every animation frame. Kept in its own
/// view so `ChatPage` and its `Composer` don't redraw when `session.rows` changes.
private struct ChatTimeline: View {
    private static let end = "chat-timeline-end"

    let session: ChatSession
    let composer: CGFloat
    @Binding var atEnd: Bool
    let scrollToEndTick: Int
    let keyboard: FocusState<Bool>.Binding
    @State private var scrolling = false

    var body: some View {
        if session.rows.isEmpty {
            Color.clear
                .contentShape(.rect)
                .onTapGesture { dismissKeyboard() }
                .accessibilityIdentifier("chat-timeline")
        } else {
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(session.rows) { row in
                            RowView(row: row, session: session)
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
                }
                .onChange(of: session.rows.last?.id) { _, _ in
                    pinToEnd(proxy)
                }
                .onChange(of: scrollToEndTick) { _, _ in
                    withAnimation(.snappy) {
                        proxy.scrollTo(Self.end, anchor: .bottom)
                    }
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

    private func pinToEnd(_ proxy: ScrollViewProxy) {
        guard !scrolling, atEnd || composer < 1 else { return }
        proxy.scrollTo(Self.end, anchor: .bottom)
    }

    private func dismissKeyboard() {
        if keyboard.wrappedValue {
            keyboard.wrappedValue = false
            Keyboard.dismiss()
        }
    }
}

/// How tall a chat's timeline's rows stand, how much bottom inset (composer + keyboard) covers it,
/// and whether it shows their end over what's at its bottom edge: its visible rect, less those
/// insets, ends no farther from their end than the button over the composer reaches, which would
/// cover what's left.
private struct TimelineEnd: Equatable {
    let height: CGFloat
    let insetBottom: CGFloat
    let shown: Bool

    nonisolated init(_ geometry: ScrollGeometry) {
        height = geometry.contentSize.height
        insetBottom = geometry.contentInsets.bottom
        let visible = geometry.visibleRect.maxY - insetBottom
        shown = visible >= height - Metrics.Chat.toEndReach
    }
}
