import KoyoWire
import SwiftUI

/// The bubble a message of the person's shows in, as the Mac draws it (`chat/message.rs`,
/// `chat/queued.rs`): the names of the files sent with it above its `content`; filled once it's
/// said, and while it `waits` its turn in the queue, an outline of dashes, as it hasn't been
/// said yet. What a long touch holds up of one that has a menu is the bubble alone. A row
/// places it with `messagePlaced`.
struct MessageBubble<Content: View>: View {
    let attachments: [Attachment]
    let waits: Bool
    @ViewBuilder let content: Content

    private var shape: RoundedRectangle {
        RoundedRectangle(cornerRadius: Metrics.Chat.bubbleCorners, style: .continuous)
    }

    var body: some View {
        VStack(alignment: .trailing, spacing: 6) {
            ForEach(attachments, id: \.self) { attachment in
                Label(attachment.name, systemImage: attachment.symbol)
                    .font(.caption)
                    .foregroundStyle(Palette.muted)
            }
            content
        }
        .padding(Metrics.Chat.bubble)
        .background {
            if waits {
                shape.strokeBorder(Palette.muted, style: StrokeStyle(lineWidth: 1, dash: [4]))
            } else {
                shape.fill(Palette.bubble)
            }
        }
        .contentShape(.contextMenuPreview, shape)
    }
}

extension View {
    /// Placed as a message of the person's is in its row: on the trailing side, leaving room on
    /// the leading one.
    func messagePlaced() -> some View {
        padding(.leading, Metrics.Chat.bubbleInset)
            .frame(maxWidth: .infinity, alignment: .trailing)
    }
}
