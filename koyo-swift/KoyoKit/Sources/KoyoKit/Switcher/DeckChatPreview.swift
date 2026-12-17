import KoyoPhone
import KoyoWire
import SwiftUI

/// A chat's card drawn for a neighbor card on the deck: only its newest rows, aligned to where its
/// live page puts them over its composer, without a scroll view, composer, reveal animator or live
/// subscription, so mounting neighbor cards never blocks on laying out long histories.
struct DeckChatPreview: View {
    let session: ChatSession
    let page: CGSize
    let bottom: CGFloat
    let composer: CGFloat
    var maxRows: Int = Self.maxRows

    /// How many trailing rows are drawn for a miniature card, enough to fill its visible band.
    static let maxRows = 4
    /// How many trailing rows an overview card shows so short messages fill its full band.
    static let overviewRows = 10
    /// How many trailing characters of a long assistant answer are kept for the miniature band.
    static let textLimit = 1600

    var body: some View {
        let composerRoom = ComposerRoom.height(for: composer)
        let contentHeight = max(0, page.height - bottom - composerRoom)
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(session.rows.suffix(maxRows))) { row in
                DeckChatRow(row: row, session: session)
            }
        }
        .padding(.horizontal, Metrics.Chat.timelineHorizontal)
        .padding(.top, Metrics.Chat.timelineVertical)
        .fixedSize(horizontal: false, vertical: true)
        .frame(width: page.width, height: contentHeight, alignment: .bottomLeading)
        .clipped()
        .frame(width: page.width, height: page.height, alignment: .topLeading)
        .background(Palette.chat)
    }

    /// The trailing slice of `text` up to `limit` characters, cut on a paragraph or line boundary
    /// when one falls in the leading half of the slice so markdown blocks stay intact. Uses an
    /// O(1) UTF-8 fast path and bounded backward indexing to avoid scanning long histories.
    static func trim(_ text: String, limit: Int = textLimit) -> String {
        guard text.utf8.count > limit,
            let start = text.index(text.endIndex, offsetBy: -limit, limitedBy: text.startIndex),
            start > text.startIndex
        else { return text }
        let tail = text[start...]
        let half = tail.index(tail.startIndex, offsetBy: limit / 2)
        if let gap = tail.range(of: "\n\n"), gap.lowerBound < half {
            return String(tail[gap.upperBound...])
        }
        if let line = tail.firstIndex(of: "\n"), line < half {
            return String(tail[tail.index(after: line)...])
        }
        return String(tail)
    }
}

/// One row of a deck card's chat preview: assistant text drawn directly as static markdown without
/// allocating an `AnswerReveal`, everything else drawn by `RowView`.
private struct DeckChatRow: View {
    let row: ChatRow
    let session: ChatSession

    var body: some View {
        if case .answer(let item) = row.shows, case .assistantText(let text) = item.body {
            MarkdownView(text: DeckChatPreview.trim(text), fills: true)
                .equatable()
                .padding(.bottom, RowView.gap(after: row.row.kind))
        } else {
            RowView(row: row, session: session)
        }
    }
}
