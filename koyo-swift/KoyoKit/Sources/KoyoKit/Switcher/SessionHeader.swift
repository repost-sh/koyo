import SwiftUI

/// What heads a tab's page and the overview, shared by both and still as one turns into the
/// other: the session's badge, stacked for a tab of several panes; its title, the folder it works
/// in after it, quieter, and what goes on in it; and under them the worktree it's open in, which opens a glass popover of
/// the worktrees with sessions open under their repositories, to switch to, then every session,
/// in the overview.
struct SessionHeader: View {
    let session: Session
    var stacked = false
    /// The repositories shown with sessions open, and the worktree the session is in; nil while
    /// it's in none the pool lists.
    let repos: [Directory.Repo]
    let place: Directory.Place?
    let choose: (Directory.Place) -> Void
    let overview: () -> Void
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
                if let place {
                    Button {
                        Keyboard.dismiss()
                        listing = true
                    } label: {
                        HStack(spacing: 4) {
                            Text(place.name)
                            Image(systemName: "chevron.down")
                                .font(.system(size: 10, weight: .semibold))
                        }
                        .font(Metrics.Header.subtitle)
                        .foregroundStyle(Palette.muted)
                        .lineLimit(1)
                        .fixedSize()
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(place.name)
                    .accessibilityHint(Words.worktreesHere)
                    .accessibilityIdentifier("worktree-menu")
                    .popover(isPresented: $listing) {
                        WorktreeSwitcher(repos: repos, current: place.id) { chosen in
                            listing = false
                            choose(chosen)
                        } overview: {
                            listing = false
                            overview()
                        }
                        .presentationCompactAdaptation(.popover)
                    }
                }
            }
        }
        .fixedSize(horizontal: false, vertical: true)
    }
}
