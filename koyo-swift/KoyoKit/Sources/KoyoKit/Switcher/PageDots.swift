import SwiftUI

/// A dot for each page, the one shown bright.
struct PageDots: View {
    let count: Int
    let at: Int

    var body: some View {
        HStack(spacing: 8) {
            ForEach(0..<count, id: \.self) { index in
                Circle()
                    .fill(
                        index == at
                            ? AnyShapeStyle(.primary) : AnyShapeStyle(.primary.opacity(0.35))
                    )
                    .frame(width: Metrics.Overview.dot, height: Metrics.Overview.dot)
            }
        }
        .accessibilityElement()
        .accessibilityLabel(Words.page(at + 1, of: count))
    }
}
