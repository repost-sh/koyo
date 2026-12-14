import SwiftUI

/// A title and, quieter after it, what it adds (where a session works, a worktree's project), on
/// one line that's never cut with an ellipsis: both while they fit; else the title alone; and a
/// title too long for the line alone ends at its edge under a short fade.
struct FittedTitle: View {
    let title: String
    var place = ""
    var titleStyle: AnyShapeStyle = AnyShapeStyle(.primary)

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                named
                if !place.isEmpty {
                    Text(place)
                        .foregroundStyle(Palette.muted)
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
                        LinearGradient(colors: [.black, .clear], startPoint: .leading, endPoint: .trailing)
                            .frame(width: 24)
                    }
                }
        }
        .lineLimit(1)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(place.isEmpty ? title : "\(title), \(place)")
    }

    private var named: some View {
        Text(title).foregroundStyle(titleStyle)
    }
}
