import SwiftUI

/// A line of a tab's info: what marks it, what it says, whole, wrapping onto the lines it takes,
/// and what goes with it at its far side.
struct InfoRow<Aside: View>: View {
    @Environment(\.palette) private var palette
    let symbol: String
    let says: String
    @ViewBuilder let aside: () -> Aside

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Metrics.Info.markGap) {
            Image(systemName: symbol)
                .font(Metrics.Info.rowMark)
                .foregroundStyle(palette.muted)
                .frame(width: Metrics.Info.mark)
                .accessibilityHidden(true)
            Text(says)
                .frame(maxWidth: .infinity, alignment: .leading)
            aside()
        }
        .accessibilityElement(children: .combine)
        .listRowBackground(palette.card)
    }
}

extension InfoRow where Aside == EmptyView {
    init(symbol: String, says: String) {
        self.init(symbol: symbol, says: says) { EmptyView() }
    }
}
