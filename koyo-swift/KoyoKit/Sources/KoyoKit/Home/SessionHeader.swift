import KoyoPhone
import KoyoWire
import SwiftUI

/// What heads a session's screen, on a pill of glass as wide as what it says: the session's badge,
/// stacked for a tab of several panes; its title, the folder it works in after it, quieter, and what
/// goes on in it; and under them the worktree it's open in. A touch on it opens a glass popover of
/// the worktrees with sessions open under their repositories, to switch to, listed as it opens.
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
        Button {
            Keyboard.dismiss()
            listing = true
        } label: {
            pill
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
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

    private var pill: some View {
        HStack(spacing: Metrics.Header.badgeGap) {
            SessionBadge(
                kind: session.badge,
                size: Metrics.Header.badge,
                stacked: stacked,
                round: true
            )
            .padding(
                .trailing,
                stacked
                    ? SessionBadge.drawnSize(kind: session.badge, size: Metrics.Header.badge).width
                        * SessionBadge.beside
                    : 0
            )
            VStack(alignment: .leading, spacing: 0) {
                HStack(spacing: Metrics.Sign.lead) {
                    FittedTitle(title: session.title, place: session.place)
                        .font(Metrics.Header.title)
                    ActivitySign(activity: session.activity)
                }
                HStack(spacing: 4) {
                    Text(worktree.head.shown)
                    Image(systemName: "chevron.down")
                        .font(.system(size: 10, weight: .semibold))
                        .accessibilityHidden(true)
                }
                .font(Metrics.Header.subtitle)
                .foregroundStyle(palette.muted)
                .lineLimit(1)
                .fixedSize()
            }
        }
        .padding(.leading, Metrics.Header.badgeInset)
        .padding(.trailing, Metrics.Header.trailing)
        .frame(height: Metrics.Header.pill)
        .contentShape(.capsule)
        .glassCapsule(interactive: true)
    }
}
