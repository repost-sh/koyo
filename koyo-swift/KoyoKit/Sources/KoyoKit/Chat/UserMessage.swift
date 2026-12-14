import KoyoWire
import SwiftUI

/// The person's message, as the Mac draws it (`chat/message.rs`): a bubble on the trailing side
/// that leaves room on the leading one, its words markdown as an answer's are, the names of the
/// files sent with it above them; cut to a few lines until a touch on Show More opens it.
struct UserMessage: View {
    let item: Item
    @State private var open = false
    /// How tall its words are, all of them.
    @State private var height: CGFloat = 0
    @ScaledMetric(relativeTo: .body) private var em: CGFloat = 16

    /// How tall its words may be until they're cut: as many lines as the Mac shows.
    private var cut: CGFloat { Metrics.Chat.collapsedLines * em * (1 + Primer.leading + 0.2) }

    var body: some View {
        if case .userMessage(let text, let attachments) = item.body {
            let long = height > cut + 1
            VStack(alignment: .trailing, spacing: 6) {
                ForEach(attachments, id: \.self) { attachment in
                    Label(attachment.name, systemImage: attachment.symbol)
                        .font(.caption)
                        .foregroundStyle(Palette.muted)
                }
                if !text.isEmpty {
                    MarkdownView(text: text, fills: false)
                        .equatable()
                        .fixedSize(horizontal: false, vertical: true)
                        .onGeometryChange(for: CGFloat.self, of: \.size.height) { height = $0 }
                        .frame(maxHeight: long && !open ? cut : nil, alignment: .top)
                        .clipped()
                }
                if long {
                    Button(open ? Words.showLess : Words.showMore) {
                        withAnimation(.snappy) { open.toggle() }
                    }
                    .font(.caption)
                    .foregroundStyle(Palette.muted)
                    .buttonStyle(.plain)
                }
            }
            .padding(Metrics.Chat.bubble)
            .background(
                Palette.bubble,
                in: .rect(cornerRadius: Metrics.Chat.bubbleCorners, style: .continuous)
            )
            .padding(.leading, Metrics.Chat.bubbleInset)
            .frame(maxWidth: .infinity, alignment: .trailing)
        }
    }
}
