import SwiftUI

/// What's said once a pane is closed, at the top, on a glass capsule: that it's closed, and a
/// button that brings it back.
struct PaneClosedToast: View {
    let undo: () -> Void

    var body: some View {
        HStack(spacing: 10) {
            Text(Words.paneClosed)
                .font(.subheadline.weight(.medium))
            Button(action: undo) {
                Image(systemName: "arrow.uturn.backward")
                    .font(.footnote.weight(.semibold))
                    .glassCircle(side: 28)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(Words.undo)
        }
        .padding(.leading, 16)
        .padding(.trailing, 6)
        .frame(height: 40)
        .glassEffect(.regular, in: .capsule)
    }
}
