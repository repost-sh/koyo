import KoyoPhone
import KoyoWire
import SwiftUI

/// What heads a session's screen: the session's badge, stacked for a tab of several panes; its
/// title, the folder it works in after it, quieter, and what goes on in it; and under them the
/// worktree it's open in, which opens a glass popover of the worktrees with sessions open under
/// their repositories, to switch to, listed as it opens.
struct SessionHeader: View {
    @Environment(\.palette) private var palette
    let session: Session
    var stacked = false
    /// The worktree the session is in, and the session open on the screen, which the worktrees
    /// with sessions open list whatever narrows the rest.
    let worktree: Worktree
    let open: SessionID
    let choose: (Directory.Place) -> Void
    @State private var listing = false

    var body: some View {
        HStack(spacing: Metrics.Header.badgeGap) {
            SessionBadge(
                kind: session.badge,
                size: Metrics.Header.badge,
                stack: stacked ? .above : nil
            )
            VStack(alignment: .leading, spacing: 1) {
                HStack(spacing: Metrics.Sign.lead) {
                    FittedTitle(title: session.title, place: session.place)
                        .font(Metrics.Header.title)
                        .accessibilityAddTraits(.isHeader)
                    ActivitySign(activity: session.activity)
                }
                Button {
                    Keyboard.dismiss()
                    listing = true
                } label: {
                    HStack(spacing: 4) {
                        Text(worktree.head.shown)
                        Image(systemName: "chevron.down")
                            .font(.system(size: 10, weight: .semibold))
                    }
                    .font(Metrics.Header.subtitle)
                    .foregroundStyle(palette.muted)
                    .lineLimit(1)
                    .fixedSize()
                }
                .buttonStyle(.plain)
                .accessibilityLabel(worktree.head.shown)
                .accessibilityHint(Words.worktreesHere)
                .accessibilityIdentifier("worktree-menu")
                .popover(isPresented: $listing) {
                    WorktreeSwitcher(open: open, current: worktree.id) { chosen in
                        listing = false
                        choose(chosen)
                    }
                    .presentationCompactAdaptation(.popover)
                }
            }
        }
        .fixedSize(horizontal: false, vertical: true)
    }
}
