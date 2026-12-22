import KoyoWire
import SwiftUI

/// What a row of a worktree's card on the home shows: the badge of the session it leads to,
/// stacked for a tab of several pages; its `title`, the session's or its tab's, the folder the
/// session works in after it, quieter; and at its end what goes on in what the row holds, or a chevron while there's nothing
/// to say.
struct RowLabel: View {
    @Environment(\.palette) private var palette
    let session: Session
    let title: String
    let stacked: Bool
    let activity: Activity

    var body: some View {
        HStack(spacing: Metrics.Home.badgeGap) {
            SessionBadge(
                kind: session.badge,
                size: Metrics.Home.badge,
                stack: stacked ? .above : nil
            )
            FittedTitle(title: title, place: session.place)
                .font(Metrics.Home.title)
            Spacer(minLength: 8)
            if activity == Activity() {
                Image(systemName: "chevron.right")
                    .font(Metrics.Home.chevron)
                    .foregroundStyle(palette.chevron)
            } else {
                ActivitySign(activity: activity)
            }
        }
        .padding(.leading, Metrics.Home.inset)
        .padding(.trailing, 20)
        .frame(height: Metrics.Home.row)
        .contentShape(.rect)
    }
}
