import KoyoWire
import SwiftUI

/// The person's message: a bubble on the trailing side that leaves room on the leading one, the
/// names of the files sent with it above its words.
struct UserMessage: View {
    let item: Item

    var body: some View {
        if case .userMessage(let text, let attachments) = item.body {
            VStack(alignment: .trailing, spacing: 6) {
                ForEach(attachments, id: \.self) { attachment in
                    Label(attachment.name, systemImage: attachment.symbol)
                        .font(.caption)
                        .foregroundStyle(Palette.muted)
                }
                if !text.isEmpty {
                    Text(AttributedString(inlineMarkdown: text))
                        .textSelection(.enabled)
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
