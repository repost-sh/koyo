import KoyoWire
import SwiftUI

/// Work one step after the other as the Mac draws it (`chat/work.rs`, `chat/rows.rs`): a step
/// alone its own line; several behind one line that says what they did in all, red marked where
/// one failed, opening on a line for each, along a hairline; and a settled turn's work behind
/// the line it folded into, opening on a line for each of its steps.
struct WorkGroup: View {
    /// What the group says, all in one.
    let line: String?
    /// Each step, with its line and how much of it shows.
    let steps: [Step]
    /// Whether it's a settled turn's fold, which opens on its steps under it, not along a line.
    let folded: Bool
    @State private var open = false

    struct Step: Identifiable {
        let item: Item
        let line: String
        let shows: Shows

        var id: String { item.id }
    }

    var body: some View {
        if !folded, steps.count == 1, let only = steps.first {
            WorkLine(item: only.item, line: only.line, shows: only.shows)
        } else {
            VStack(alignment: .leading, spacing: 6) {
                Button {
                    withAnimation(.snappy) { open.toggle() }
                } label: {
                    summary
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(open ? .isSelected : [])
                .accessibilityIdentifier(folded ? "chat-fold" : "chat-work")
                if open {
                    VStack(alignment: .leading, spacing: 6) {
                        ForEach(steps) { step in
                            WorkLine(item: step.item, line: step.line, shows: step.shows)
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

    /// The line the steps are behind, and an arrow that says whether they show.
    private var summary: some View {
        HStack(alignment: .firstTextBaseline, spacing: 4) {
            FittedTitle(title: line ?? "", titleStyle: AnyShapeStyle(Palette.muted))
            if steps.contains(where: { $0.item.status == .failed }) {
                Image(systemName: "xmark.circle")
                    .font(.caption)
                    .foregroundStyle(Palette.failed)
                    .accessibilityLabel(Words.failedStep)
            }
            Image(systemName: open ? "chevron.down" : "chevron.right")
                .font(.caption2.weight(.semibold))
                .accessibilityHidden(true)
        }
        .font(Metrics.Chat.work)
        .foregroundStyle(Palette.muted)
        .contentShape(.rect)
    }
}
