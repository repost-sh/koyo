import SwiftUI

/// What's said once a pane or a tab is closed, at the top, on a glass capsule: that it's closed,
/// and while the Mac keeps what it took, a button that brings it back.
struct PaneClosedToast: View {
    let closed: PaneKeeper.Closed
    let undo: () -> Void

    var body: some View {
        HStack(spacing: 10) {
            Text(closed.tab ? Words.tabClosed : Words.paneClosed)
                .font(.subheadline.weight(.medium))
            if closed.reopen != nil {
                Button(action: undo) {
                    Image(systemName: "arrow.uturn.backward")
                        .font(.footnote.weight(.semibold))
                        .glassCircle(side: 28)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Words.undo)
                .accessibilityIdentifier("undo-close")
            }
        }
        .padding(.leading, 16)
        .padding(.trailing, closed.reopen == nil ? 16 : 6)
        .frame(height: 40)
        .glassEffect(.regular, in: .capsule)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("pane-closed")
    }
}
