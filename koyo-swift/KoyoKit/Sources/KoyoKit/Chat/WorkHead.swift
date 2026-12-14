import SwiftUI

/// The line work opens and closes on, a step's or that of steps behind one line, as the Mac
/// draws it (`chat/rows.rs`): what it says, `label`, its parts `spacing` apart, and where it
/// `opens`, an arrow that says whether it's `open`; a touch turns it, `turn`. It goes by `id`.
struct WorkHead<Label: View>: View {
    let open: Bool
    let opens: Bool
    let spacing: CGFloat
    let id: String
    let turn: () -> Void
    @ViewBuilder let label: Label

    var body: some View {
        Button {
            withAnimation(.snappy) { turn() }
        } label: {
            HStack(alignment: .firstTextBaseline, spacing: spacing) {
                label
                if opens {
                    Image(systemName: open ? "chevron.down" : "chevron.right")
                        .font(.caption2.weight(.semibold))
                        .accessibilityHidden(true)
                }
            }
            .font(Metrics.Chat.work)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .disabled(!opens)
        .accessibilityAddTraits(open ? .isSelected : [])
        .accessibilityIdentifier(id)
    }
}
