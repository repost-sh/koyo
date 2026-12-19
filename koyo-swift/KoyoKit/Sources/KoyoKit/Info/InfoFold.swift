import SwiftUI

/// A line of a tab's info that opens at a touch to the lines under it, its chevron turning down as
/// it does. The lines under it stand in the list as rows of their own, with no rule between them,
/// so they read as part of the line they're under.
struct InfoFold<Line: View, Under: View>: View {
    @Binding var open: Bool
    @ViewBuilder let line: () -> Line
    @ViewBuilder let under: () -> Under

    var body: some View {
        FoldButton(open: $open, label: line)
            .listRowSeparator(open ? .hidden : .automatic, edges: .bottom)
        if open {
            under()
                .listRowInsets(.vertical, Metrics.Info.underInset)
                .listRowSeparator(.hidden, edges: .top)
        }
    }
}

/// A line that opens and closes at a touch, under it `detail` while it's open, if there's any, and
/// its chevron, turned down then.
struct FoldButton<Label: View>: View {
    @Environment(\.palette) private var palette
    @Binding var open: Bool
    var detail: String?
    @ViewBuilder let label: () -> Label

    var body: some View {
        Button {
            withAnimation(.snappy) { open.toggle() }
        } label: {
            VStack(alignment: .leading, spacing: 4) {
                HStack(alignment: .firstTextBaseline, spacing: Metrics.Info.markGap) {
                    label()
                    Image(systemName: "chevron.right")
                        .font(Metrics.Home.chevron)
                        .foregroundStyle(palette.chevron)
                        .rotationEffect(.degrees(open ? 90 : 0))
                        .accessibilityHidden(true)
                }
                if open, let detail {
                    PlanDetail(says: detail)
                }
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
        .accessibilityValue(open ? Words.opened : Words.closed)
    }
}
