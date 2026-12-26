import KoyoPhone
import KoyoWire
import SwiftUI

/// The bubble a message of the person's shows in, as the Mac draws it (`chat/message.rs`,
/// `chat/queued.rs`): the pictures sent with it, then the names of its other files, above its
/// `content`; filled with the accent, toned down, once it's said, what's in it drawn in the
/// palette's `inBubble`, and while it `waits` its turn in the queue, an outline of
/// dashes, as it hasn't been said yet. A touch anywhere on it is a touch on it, inside the dashes
/// too. A row places it with `messagePlaced`.
struct MessageBubble<Content: View>: View {
    @Environment(\.palette) private var palette
    let attachments: [Attachment]
    let session: ChatSession
    let waits: Bool
    /// Whether it points at the person, as the last they said does.
    let tail: Bool
    @ViewBuilder let content: Content

    /// The pictures sent with it, two to a row.
    private var pictures: [[Attachment]] {
        let pictures = attachments.filter(\.isPicture)
        return stride(from: 0, to: pictures.count, by: 2).map { at in
            Array(pictures[at..<min(at + 2, pictures.count)])
        }
    }

    private var shape: RoundedRectangle {
        RoundedRectangle(cornerRadius: Metrics.Chat.bubbleCorners, style: .circular)
    }

    /// The colours of what's in it: a waiting one stands on the canvas, not on the fill.
    private var inside: Palette { waits ? palette : palette.inBubble }

    var body: some View {
        VStack(alignment: .trailing, spacing: 6) {
            ForEach(pictures.indices, id: \.self) { row in
                HStack(spacing: 6) {
                    ForEach(pictures[row]) { picture in
                        PictureTile(
                            picture: picture,
                            album: session,
                            side: Metrics.Chat.attachedPicture
                        )
                    }
                }
            }
            ForEach(attachments.filter { !$0.isPicture }) { attachment in
                Label(attachment.name, systemImage: attachment.symbol)
                    .font(.caption)
                    .foregroundStyle(inside.muted)
            }
            content
        }
        .environment(\.palette, inside)
        .padding(Metrics.Chat.bubble)
        .background {
            if waits {
                shape.strokeBorder(palette.muted, style: StrokeStyle(lineWidth: 1, dash: [4]))
            } else {
                BubbleShape(points: tail ? .trailing : nil).fill(palette.bubble)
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
