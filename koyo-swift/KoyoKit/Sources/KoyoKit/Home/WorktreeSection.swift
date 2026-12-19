import KoyoPhone
import KoyoWire
import SwiftUI

/// A worktree with sessions open on the home's list: its name (`WorktreeHeader`), how its
/// container's making goes, and its sessions, as rows on a card, unless folded away.
struct WorktreeSection: View {
    @Environment(\.palette) private var palette
    let place: Directory.Place
    let project: Project
    let made: (PhoneFailure?) -> Void
    @Environment(Navigator.self) private var navigator

    var body: some View {
        VStack(alignment: .leading, spacing: Metrics.Home.worktreeGap) {
            WorktreeHeader(place: place, project: project, made: made)
            if let said = place.worktree.said {
                ContainerLine(said: said, failed: place.worktree.container == .failed)
                    .padding(.leading, Metrics.Home.inset)
            }
            if !navigator.folded.contains(place.id), !place.sessions.isEmpty {
                rows
            }
        }
    }

    /// Its sessions as rows on a card.
    private var rows: some View {
        VStack(spacing: 0) {
            ForEach(Array(place.sessions.enumerated()), id: \.element.id) { index, session in
                if index > 0 {
                    Divider()
                        .overlay(palette.hairline)
                        .padding(.leading, 61)
                        .padding(.trailing, 20)
                }
                SessionRow(
                    session: session,
                    stacked: navigator.panes.isStacked(session.id, in: place.worktree)
                )
            }
        }
        .card(cornerRadius: Metrics.Home.corners)
    }
}

/// What the Mac's row says of a worktree's container in Cloud: the step of its making under way,
/// beside a spinner, or the one that failed, beside its X.
private struct ContainerLine: View {
    @Environment(\.palette) private var palette
    let said: String
    let failed: Bool

    var body: some View {
        Group {
            if failed {
                Label(said, systemImage: "xmark.circle")
                    .foregroundStyle(palette.failed)
            } else {
                Standing(words: said, working: true)
                    .foregroundStyle(palette.muted)
            }
        }
        .font(.footnote)
    }
}
