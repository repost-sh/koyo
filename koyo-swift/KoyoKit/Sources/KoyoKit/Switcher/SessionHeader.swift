import SwiftUI

/// What heads a tab's page and the overview, shared by both and still as one turns into the
/// other: the session's badge, stacked for a tab of several panes; its title, the folder it works
/// in after it, quieter; and under them the worktree it's open in, which opens a glass popover of
/// the host's worktrees under their projects, to switch to, then every session, in the overview.
struct SessionHeader: View {
    let session: Session
    var stacked = false
    /// The host's worktrees with sessions open, and the one the session is in; nil while it's in
    /// none the pool lists.
    let host: Directory.Host?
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
                FittedTitle(title: session.title, place: session.place)
                    .font(Metrics.Header.title)
                    .accessibilityAddTraits(.isHeader)
                if let place, let host {
                    Button {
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
                        WorktreeSwitcher(host: host, current: place.id) { chosen in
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
