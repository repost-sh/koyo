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
/// its chat while it shows, and asks what the chat's agent offers once it knows the agent.
struct ChatPage: View {
    let tab: ChatTab
    let insets: EdgeInsets
    @Environment(Phone.self) private var phone
    /// Whether the prompt has the keyboard.
    @FocusState private var keyboard: Bool
    /// Where the timeline is scrolled to, which the button over the composer takes to its end.
    @State private var position = ScrollPosition(edge: .bottom)
    /// Whether the timeline shows its end, as it does while its rows are no taller than the room
    /// for them.
    @State private var atEnd = true

    /// What the line over the chat says while its host isn't connected; nil while it's
    /// connected, or the pool doesn't list it.
    private var hostLine: (words: String, calling: Bool)? {
        phone.device(tab.session.key.host).flatMap(Words.hostLine)
    }

    var body: some View {
        let session = tab.session
        timeline
            .overlay(alignment: .bottom) {
                VStack {
                    if !atEnd {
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
                    typing: tab.made,
                    sends: hostLine == nil,
                    focused: $keyboard
                )
            }
            .safeAreaPadding(.bottom, insets.bottom)
            .overlay(alignment: .top) {
                FailureBanner(failure: session.failure, host: phone.device(session.key.host))
                    .padding(.top, insets.top)
            }
            .background(Palette.chat)
            .task { await session.open() }
            .task(id: session.thread?.provider) { await session.offer() }
            .onDisappear { Task { await session.leave() } }
            .onChange(of: keyboard) { _, now in tab.keyboard = now }
            .onChange(of: tab.keyboard) { _, now in keyboard = now }
    }

    /// The rows, newest at the bottom, over the composer when they're fewer than fill the
    /// screen, opening at their end and kept there while it shows, as they grow or shrink and as
    /// the room for them does.
    private var timeline: some View {
        ScrollView {
            ChatRows(session: tab.session)
                .padding(.horizontal, 18)
                .padding(.vertical, 12)
        }
        .scrollPosition($position)
        .defaultScrollAnchor(.bottom)
        .onScrollGeometryChange(for: Bool.self, of: Self.showsEnd) { _, shows in
            atEnd = shows
        }
        .scrollDismissesKeyboard(.interactively)
        .simultaneousGesture(TapGesture().onEnded { keyboard = false })
        .scrollEdgeEffectHidden(false, for: .all)
        .scrollEdgeEffectStyle(.soft, for: .all)
        .accessibilityIdentifier("chat-timeline")
    }

    /// Whether a timeline scrolled as `geometry` says shows its end over what's at its bottom
    /// edge, the composer's bar and the room under it: its visible rect, less those insets, ends
    /// no farther from its rows' end than the button over the composer reaches, which would
    /// cover what's left.
    nonisolated private static func showsEnd(_ geometry: ScrollGeometry) -> Bool {
        let shown = geometry.visibleRect.maxY - geometry.contentInsets.bottom
        return shown >= geometry.contentSize.height - Metrics.Chat.toEndReach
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

/// A chat's rows, newest at the bottom: the one view that reads which rows the chat has, so the
/// page and its composer aren't drawn again as a row comes or goes, and each row reads what it
/// shows itself (`RowView`), so none of these is drawn again as one grows.
private struct ChatRows: View {
    let session: ChatSession

    var body: some View {
        LazyVStack(alignment: .leading, spacing: 0) {
            ForEach(session.rows) { row in
                RowView(row: row, session: session)
            }
        }
    }
}
