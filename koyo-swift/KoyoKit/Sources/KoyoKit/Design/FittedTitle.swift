import KoyoWire
import SwiftUI

/// A title and, quieter after it, what it adds (where a session works, a worktree's project), on
/// one line that's never cut with an ellipsis: both while they fit; else the title alone; and a
/// title too long for the line alone ends under a short fade, gone before its edge.
struct FittedTitle: View {
    @Environment(\.palette) private var palette
    let title: String
    var place = ""
    var titleStyle = AnyShapeStyle(.primary)

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                named
                if !place.isEmpty {
                    Text(place)
                        .foregroundStyle(palette.muted)
                }
            }
            .fixedSize()
            named
                .fixedSize()
            named
                .fixedSize()
                .frame(minWidth: 0, idealWidth: 0, maxWidth: .infinity, alignment: .leading)
                .clipped()
                .mask {
                    HStack(spacing: 0) {
                        Rectangle()
                        LinearGradient(stops: Self.fade, startPoint: .leading, endPoint: .trailing)
                            .frame(width: 28)
                    }
                }
        }
        .lineLimit(1)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(place.isEmpty ? title : "\(title), \(place)")
    }

    /// The fade at the end of a title too long for the line: quickly at first, then gone before
    /// the edge, so no part of a letter cut by the edge shows.
    private static let fade: [Gradient.Stop] = [
        .init(color: .black, location: 0),
        .init(color: .black.opacity(0.35), location: 0.45),
        .init(color: .clear, location: 0.85),
    ]

    private var named: some View {
        Text(title).foregroundStyle(titleStyle)
    }
}
