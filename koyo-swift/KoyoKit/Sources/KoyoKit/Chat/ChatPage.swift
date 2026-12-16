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
struct ChatPage: View {
    let tab: ChatTab
    let insets: EdgeInsets
    let composer: CGFloat
    let follows: Bool
    @Environment(Phone.self) private var phone
    /// Whether the prompt has the keyboard.
    @FocusState private var keyboard: Bool
    /// Where the timeline is scrolled to, which the button over the composer takes to its end.
    @State private var position = ScrollPosition(edge: .bottom)
    /// Whether the timeline shows its end, as it does while its rows are no taller than the room
    /// for them.
    @State private var atEnd = true
    /// Whether the person's finger is actively dragging the timeline.
    @State private var dragging = false
    /// How tall the composer's bar stands, which a chat's card leaves under its newest rows
    /// (`ComposerRoom`).
    @State private var composerHeight: CGFloat = 0
    /// Whether the page follows its chat now.
    @State private var following = false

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
            position: $position,
            atEnd: $atEnd,
            dragging: $dragging,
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
        .safeAreaBar(edge: .top, spacing: 0) {
            VStack(spacing: 0) {
                Color.clear.frame(height: insets.top)
                if let hostLine {
                    HostLine(words: hostLine.words, calling: hostLine.calling)
                        .accessibilityIdentifier("chat-link")
                }
            }
        }
        .safeAreaBar(edge: .bottom, spacing: 0) {
            Composer(
                session: session,
                provider: session.thread?.provider,
                typing: composer == 1 && tab.made,
                sends: hostLine == nil,
                focused: $keyboard
            )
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
        .onAppear { follow(follows) }
        .onChange(of: follows) { _, now in follow(now) }
        .onDisappear { follow(false) }
        .task(id: session.thread?.provider) {
            if composer > 0 { await session.offer() }
        }
        .onChange(of: composer > 0) { _, shows in
            if shows, session.catalog == nil { Task { await session.offer() } }
        }
        .onChange(of: composer == 1) { _, upClose in
            if upClose, tab.made {
                keyboard = true
            } else if !upClose {
                keyboard = false
            }
        }
        .onChange(of: keyboard) { _, now in
            if now, tab.made { tab.made = false }
        }
    }

    /// Follows the chat from now on, or stops, keeping what it shows.
    private func follow(_ now: Bool) {
        guard now != following else { return }
        following = now
        let session = tab.session
        Task {
            if now { await session.open() } else { await session.leave() }
        }
    }

    /// The round glass button over the composer that takes the timeline back to its end.
    private var toEnd: some View {
        Button {
            withAnimation(.snappy) { position.scrollTo(edge: .bottom) }
        } label: {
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

/// A chat's timeline, deferred until rows exist so `.defaultScrollAnchor(.bottom, for: .initialOffset)`
/// mounts against the loaded `LazyVStack` instead of an empty one (preventing SwiftUI from laying
/// out a long chat top-down and stranding the viewport when rows arrive asynchronously from the
/// host). Kept in its own view so `ChatPage` and its `Composer` don't redraw when `session.rows`
/// changes.
private struct ChatTimeline: View {
    let session: ChatSession
    let composer: CGFloat
    @Binding var position: ScrollPosition
    @Binding var atEnd: Bool
    @Binding var dragging: Bool
    let keyboard: FocusState<Bool>.Binding

    var body: some View {
        if session.rows.isEmpty {
            Color.clear
                .contentShape(.rect)
                .onTapGesture {
                    if keyboard.wrappedValue {
                        keyboard.wrappedValue = false
                        Keyboard.dismiss()
                    }
                }
                .accessibilityIdentifier("chat-timeline")
        } else {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(session.rows) { row in
                        RowView(row: row, session: session)
                    }
                }
                .padding(.horizontal, Metrics.Chat.timelineHorizontal)
                .padding(.vertical, Metrics.Chat.timelineVertical)
            }
            .scrollPosition($position)
            .defaultScrollAnchor(.bottom, for: .initialOffset)
            .defaultScrollAnchor(.bottom, for: .alignment)
            .defaultScrollAnchor(atEnd || composer < 1 ? .bottom : nil, for: .sizeChanges)
            .onScrollPhaseChange { _, phase in
                dragging = phase == .interacting
            }
            .onScrollGeometryChange(for: TimelineEnd.self, of: TimelineEnd.init) { before, now in
                if now.height != before.height, !dragging, atEnd || before.shown || composer < 1 {
                    position.scrollTo(edge: .bottom)
                } else {
                    atEnd = now.shown
                }
            }
            .scrollDismissesKeyboard(.interactively)
            .simultaneousGesture(
                TapGesture().onEnded {
                    if keyboard.wrappedValue {
                        keyboard.wrappedValue = false
                        Keyboard.dismiss()
                    }
                }
            )
            .scrollEdgeEffectHidden(false, for: .all)
            .scrollEdgeEffectStyle(.soft, for: .all)
            .accessibilityIdentifier("chat-timeline")
        }
    }
}

/// How tall a chat's timeline's rows stand, and whether it shows their end over what's at its
/// bottom edge, the composer's bar and the room under it: its visible rect, less those insets,
/// ends no farther from their end than the button over the composer reaches, which would cover
/// what's left.
private struct TimelineEnd: Equatable {
    let height: CGFloat
    let shown: Bool

    nonisolated init(_ geometry: ScrollGeometry) {
        height = geometry.contentSize.height
        let visible = geometry.visibleRect.maxY - geometry.contentInsets.bottom
        shown = visible >= height - Metrics.Chat.toEndReach
    }
}
