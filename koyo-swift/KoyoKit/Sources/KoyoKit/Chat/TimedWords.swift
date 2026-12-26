import SwiftUI

/// What a message says, with when it was said, `at`, as the Mac draws them (`chat/bubble.rs`): the
/// time beside the end of a paragraph where both fit and it may stand `beside` it, else under them,
/// on the trailing side, after what else is said there, its `foot`.
struct TimedWords<Content: View, Foot: View>: View {
    @Environment(\.palette) private var palette
    let at: Date?
    let beside: Bool
    @ViewBuilder let content: Content
    @ViewBuilder let foot: Foot

    var body: some View {
        BesideOrUnder(beside: beside) {
            VStack(alignment: .leading, spacing: 10) { content }
            HStack(alignment: .firstTextBaseline, spacing: Metrics.Chat.timeGap) {
                foot
                if let at {
                    Text(at, format: Date.FormatStyle(date: .omitted, time: .shortened))
                        .font(Metrics.Chat.time)
                        .monospacedDigit()
                        .foregroundStyle(palette.muted)
                }
            }
        }
    }
}

extension String {
    /// Whether it says no more than a paragraph: a list, a table or code takes lines of its own, and
    /// when it was said goes under them.
    var isAParagraph: Bool { !trimmingCharacters(in: .whitespacesAndNewlines).contains("\n") }
}

/// Lays its second view out beside the end of its first where there's room, else under it, on the
/// trailing side.
private struct BesideOrUnder: Layout {
    let beside: Bool

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let time = subviews[1].sizeThatFits(.unspecified)
        let words = subviews[0].sizeThatFits(Self.room(proposal))
        guard time.height > 0 else { return words }
        let line = words.width + Metrics.Chat.timeGap + time.width
        if beside, line <= proposal.width ?? .infinity {
            return CGSize(width: line, height: max(words.height, time.height))
        }
        return CGSize(
            width: max(words.width, time.width),
            height: words.height + Metrics.Chat.timeUnder + time.height
        )
    }

    func placeSubviews(
        in bounds: CGRect,
        proposal: ProposedViewSize,
        subviews: Subviews,
        cache: inout ()
    ) {
        subviews[0].place(at: bounds.origin, proposal: Self.room(proposal))
        subviews[1].place(
            at: CGPoint(x: bounds.maxX, y: bounds.maxY),
            anchor: .bottomTrailing,
            proposal: .unspecified
        )
    }

    /// The room the words have: as wide as both do, and as tall as they need.
    private static func room(_ proposal: ProposedViewSize) -> ProposedViewSize {
        ProposedViewSize(width: proposal.width, height: nil)
    }
}
