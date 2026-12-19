import KoyoWire
import SwiftUI

/// The bubble a message of the person's shows in, as the Mac draws it (`chat/message.rs`,
/// `chat/queued.rs`): the names of the files sent with it above its `content`; filled once it's
/// said, and while it `waits` its turn in the queue, an outline of dashes, as it hasn't been
/// said yet. A touch anywhere on it is a touch on it, inside the dashes too. A row places it with
/// `messagePlaced`.
struct MessageBubble<Content: View>: View {
    @Environment(\.palette) private var palette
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
                    .foregroundStyle(palette.muted)
            }
            content
        }
        .padding(Metrics.Chat.bubble)
        .background {
            if waits {
                shape.strokeBorder(palette.muted, style: StrokeStyle(lineWidth: 1, dash: [4]))
            } else {
                shape.fill(palette.bubble)
            }
        }
        .contentShape(shape)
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
