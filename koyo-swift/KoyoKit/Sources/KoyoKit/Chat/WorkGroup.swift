import KoyoWire
import SwiftUI

/// Work one step after the other as the Mac draws it (`chat/work.rs`, `chat/rows.rs`): a step
/// alone its own line; several behind one line that says what they did in all, red marked where
/// one failed, opening on a line for each, along a hairline; and a settled turn's work behind
/// the line it folded into, opening on a line for each of its steps.
struct WorkGroup: View {
    /// What the group says, all in one.
    let line: String?
    /// Each step, as the core shows it.
    let steps: [Step]
    /// Whether it's a settled turn's fold, which opens on its steps under it, not along a line.
    let folded: Bool
    @State private var open = false

    struct Step: Identifiable {
        let item: Item
        let shown: WorkShown

        var id: String { item.id }
    }

    var body: some View {
        if !folded, steps.count == 1, let only = steps.first {
            WorkLine(item: only.item, shown: only.shown)
        } else {
            VStack(alignment: .leading, spacing: 6) {
                WorkHead(
                    open: open,
                    opens: true,
                    spacing: 4,
                    id: folded ? "chat-fold" : "chat-work",
                    turn: { open.toggle() }
                ) {
                    FittedTitle(title: line ?? "", titleStyle: AnyShapeStyle(Palette.muted))
                    if steps.contains(where: { $0.item.status == .failed }) {
                        Image(systemName: "xmark.circle")
                            .font(.caption)
                            .foregroundStyle(Palette.failed)
                            .accessibilityLabel(Words.failedStep)
                    }
                }
                .foregroundStyle(Palette.muted)
                if open {
                    VStack(alignment: .leading, spacing: 6) {
                        ForEach(steps) { step in
                            WorkLine(item: step.item, shown: step.shown)
                        }
                    }
                    .padding(.leading, folded ? 0 : 12)
                    .overlay(alignment: .leading) {
                        if !folded {
                            Rectangle().fill(Palette.hairline).frame(width: 1)
                        }
                    }
                }
            }
        }
    }
}
