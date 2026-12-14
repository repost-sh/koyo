import KoyoPhone
import KoyoWire
import SwiftUI

/// A chat's picture on its card in the overview, while it isn't the tab: its timeline as its page
/// draws it, at the page's size, `page`, for the overview to scale down, its last rows ending
/// `seen` down the page, at the card's bottom. While `live`, as while the overview shows its
/// page, it follows the chat, so what's said, and the glow of a turn at work, show as they come;
/// off its page, nothing of it is drawn or followed.
struct ChatCard: View {
    let page: CGSize
    let seen: CGFloat
    let live: Bool
    @State private var session: ChatSession
    /// Whether it follows the chat now.
    @State private var following = false

    /// How many of its last rows it lays out: more than a card's picture holds.
    private static let rows = 12

    init(chat: ChatSession, page: CGSize, seen: CGFloat, live: Bool) {
        _session = State(initialValue: chat)
        self.page = page
        self.seen = seen
        self.live = live
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let view = session.view {
                ForEach(view.rows.suffix(Self.rows)) { row in
                    RowView(row: row, view: view, session: session)
                        .padding(.bottom, RowView.gap(after: row.kind))
                }
            }
        }
        .padding(.horizontal, 18)
        .padding(.bottom, 12)
        .frame(width: page.width, height: seen, alignment: .bottom)
        .clipped()
        .frame(width: page.width, height: page.height, alignment: .top)
        .background(Palette.chat)
        .allowsHitTesting(false)
        .onAppear { follow(live) }
        .onChange(of: live) { _, now in follow(now) }
        .onDisappear { follow(false) }
    }

    /// Follows the chat from now on, or stops.
    private func follow(_ now: Bool) {
        guard now != following else { return }
        following = now
        let session = session
        Task {
            if now { await session.open() } else { await session.leave() }
        }
    }
}
