import KoyoPhone
import KoyoWire
import SwiftUI

/// A chat's page, a page of the zoom space as a terminal's is (`TabSpace`), the whole screen
/// (`docs/chat.md` 5): its timeline as the core lays it out, newest at the bottom, scrolling
/// under the space's floating header and the system's soft blur at its top and bottom edges;
/// `insets` the header's bottom and what it keeps clear at its bottom edge, the keyboard while
/// it's up; and over its bottom edge the composer, which sends text, photos and files, stops a
/// turn, and answers what the agent asks in its rows. It opens at its end and keeps it in sight
/// as rows come and grow, as what's over its bottom changes, and as a message is sent, while the
/// person is there; scrolled away, it stays where they left it, and a round glass button over
/// the composer takes it back to its end. A touch on the chat, or a drag down it, lets the
/// keyboard go. While its host isn't connected a line says so and nothing is sent, what's
/// written staying, as the Mac keeps a draft.
struct ChatPage: View {
    let tab: ChatTab
    let insets: EdgeInsets
    @Environment(Phone.self) private var phone
    /// Whether the prompt has the keyboard.
    @FocusState private var typing: Bool
    /// Where the timeline's rows are on the screen, all of them, the end of the last their
    /// bottom.
    @State private var rows = CGRect.zero
    /// Where the composer's top is on the screen, which the rows end over while their end shows.
    @State private var composerTop = CGFloat.infinity

    /// What the timeline's end goes by, under its last row.
    private static let end = "end"

    /// What the line over the chat says while its host isn't connected; nil while it's
    /// connected, or the pool doesn't list it.
    private var hostLine: (words: String, calling: Bool)? {
        phone.device(tab.session.key.host).flatMap(Words.hostLine)
    }

    /// Whether the timeline shows its end over the composer, as it does when the rows are no
    /// taller than the room for them; it then keeps showing it.
    private var atEnd: Bool { Self.shows(rows.maxY, over: composerTop) }

    var body: some View {
        let session = tab.session
        ScrollViewReader { proxy in
            timeline(proxy)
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
                    VStack(spacing: Metrics.Chat.toEndGap) {
                        if !atEnd {
                            toEnd(proxy)
                        }
                        Composer(
                            session: session,
                            provider: session.view?.thread.provider,
                            typing: tab.made,
                            sends: hostLine == nil,
                            focused: $typing
                        )
                        .onGeometryChange(for: CGFloat.self, of: Self.top) {
                            composerMoved(from: $0, to: $1, proxy)
                        }
                    }
                    .animation(.snappy, value: atEnd)
                }
        }
        .safeAreaPadding(.bottom, insets.bottom)
        .overlay(alignment: .top) {
            FailureBanner(failure: session.failure, host: phone.device(session.key.host))
                .padding(.top, insets.top)
        }
        .background(Palette.chat)
        .task { await session.open() }
        .onChange(of: typing) { _, now in tab.keyboard = now }
        .onChange(of: tab.keyboard) { _, now in typing = now }
    }

    /// The rows, newest at the bottom, over the composer when they're fewer than fill the
    /// screen, opening at their end and kept there while it shows, as they grow or shrink;
    /// `proxy` scrolls them.
    private func timeline(_ proxy: ScrollViewProxy) -> some View {
        let session = tab.session
        return ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                if let view = session.view {
                    ForEach(view.rows) { row in
                        RowView(row: row, view: view, session: session)
                            .padding(.bottom, RowView.gap(after: row.kind))
                    }
                }
                Color.clear.frame(height: 1).id(Self.end)
            }
            .onGeometryChange(for: CGRect.self, of: Self.frame) {
                rowsChanged(from: $0, to: $1, proxy)
            }
            .padding(.horizontal, 18)
            .padding(.vertical, 12)
        }
        .defaultScrollAnchor(.bottom, for: .initialOffset)
        .defaultScrollAnchor(.bottom, for: .alignment)
        .scrollDismissesKeyboard(.interactively)
        .simultaneousGesture(TapGesture().onEnded { typing = false })
        .scrollEdgeEffectHidden(false, for: .all)
        .scrollEdgeEffectStyle(.soft, for: .all)
        .accessibilityIdentifier("chat-timeline")
    }

    /// The rows on the screen moved from `before` to `now`: grown or shrunk while their end
    /// showed, they're scrolled to it again, `proxy` scrolling them.
    private func rowsChanged(from before: CGRect, to now: CGRect, _ proxy: ScrollViewProxy) {
        if now.height != before.height, Self.shows(before.maxY, over: composerTop) {
            proxy.scrollTo(Self.end, anchor: .bottom)
        }
        rows = now
    }

    /// The composer's top moved on the screen from `before` to `now`, as the keyboard came or
    /// went or what's written grew: while the rows' end showed, they're scrolled to it again.
    private func composerMoved(from before: CGFloat, to now: CGFloat, _ proxy: ScrollViewProxy) {
        if now != before, Self.shows(rows.maxY, over: before) {
            proxy.scrollTo(Self.end, anchor: .bottom)
        }
        composerTop = now
    }

    /// Where a view is on the screen, and where its top is.
    nonisolated private static func frame(_ geometry: GeometryProxy) -> CGRect {
        geometry.frame(in: .global)
    }

    nonisolated private static func top(_ geometry: GeometryProxy) -> CGFloat {
        geometry.frame(in: .global).minY
    }

    /// How far over the composer the rows may end and still show their end.
    private static let slack: CGFloat = 36

    /// Whether rows ending at `bottom` on the screen show their end over a composer whose top
    /// is at `top`.
    private static func shows(_ bottom: CGFloat, over top: CGFloat) -> Bool {
        bottom <= top + slack
    }

    /// The round glass button over the composer that takes the timeline back to its end.
    private func toEnd(_ proxy: ScrollViewProxy) -> some View {
        Button {
            withAnimation(.snappy) { proxy.scrollTo(Self.end, anchor: .bottom) }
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
