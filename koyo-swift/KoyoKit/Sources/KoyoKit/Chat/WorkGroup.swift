import KoyoPhone
import KoyoWire
import SwiftUI

/// Work one step after the other as the Mac draws it (`chat/work.rs`, `chat/rows.rs`): a step
/// alone its own line; several behind one line that says what they did in all, red marked where
/// one failed, opening on a line for each, along a hairline; and a settled turn's work behind
/// the line it folded into, opening on a line for each of its steps. Closed, the pictures its
/// steps gave back show under its line.
struct WorkGroup: View {
    @Environment(\.palette) private var palette
    /// What the group says, all in one.
    let line: String?
    /// Each step, as the core shows it.
    let steps: [WorkStep]
    /// Whether it's a settled turn's fold, which opens on its steps under it, not along a line.
    let folded: Bool
    let session: ChatSession
    @State private var open = false

    var body: some View {
        if !folded, steps.count == 1, let only = steps.first {
            WorkLine(item: only.item, shown: only.shown, session: session)
        } else {
            VStack(alignment: .leading, spacing: 6) {
                WorkHead(
                    open: open,
                    opens: true,
                    spacing: 4,
                    id: folded ? "chat-fold" : "chat-work",
                    turn: { open.toggle() }
                ) {
                    FittedTitle(title: line ?? "", titleStyle: AnyShapeStyle(palette.muted))
                    if steps.contains(where: { $0.item.status == .failed }) {
                        Image(systemName: "xmark.circle")
                            .font(.caption)
                            .foregroundStyle(palette.failed)
                            .accessibilityLabel(Words.failedStep)
                    }
                }
                .foregroundStyle(palette.muted)
                if !open {
                    WorkPictures(pictures: steps.flatMap(\.item.pictures), session: session)
                }
                if open {
                    VStack(alignment: .leading, spacing: 6) {
                        ForEach(steps) { step in
                            WorkLine(item: step.item, shown: step.shown, session: session)
                        }
                    }
                    .padding(.leading, folded ? 0 : 12)
                    .overlay(alignment: .leading) {
                        if !folded {
                            Rectangle().fill(palette.hairline).frame(width: 1)
                        }
                    }
                }
            }
        }
    }
}
