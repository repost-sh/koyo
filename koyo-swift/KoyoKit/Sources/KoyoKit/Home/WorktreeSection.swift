import KoyoPhone
import KoyoWire
import SwiftUI

/// A worktree on the home's list: its name (`WorktreeHeader`), how its
/// container's making goes, and its sessions, if it has any, as rows on a card, unless folded away, as the Mac's
/// sidebar lists its tabs: a tab of the Mac's layout of it with several pages or a terminal
/// group on one row (`TabRow`), and every other session on a row of its own
/// (`SessionRow`), with its move back in the worktree's terminal group, if it's a terminal a Mac
/// shows alone in its tab, in a pane of its own.
struct WorktreeSection: View {
    @Environment(\.palette) private var palette
    let place: Directory.Place
    let project: Project
    /// Told what asking a host something there came to: its failure, or nil.
    let asked: (DeviceKey, PhoneFailure?) -> Void
    @Environment(Navigator.self) private var navigator
    @Environment(Phone.self) private var phone

    var body: some View {
        VStack(alignment: .leading, spacing: Metrics.Home.worktreeGap) {
            WorktreeHeader(place: place, project: project) { failed in
                asked(place.host.key, failed)
            }
            if let said = place.worktree.said {
                ContainerLine(said: said, failed: place.worktree.container == .failed)
                    .padding(.leading, Metrics.Home.inset)
            }
            if !navigator.folded.contains(place.id), !place.rows.isEmpty {
                rows
            }
        }
    }

    /// Its sessions as rows on a card.
    private var rows: some View {
        VStack(spacing: 0) {
            let rows = place.rows
            ForEach(Array(rows.enumerated()), id: \.element.id) { index, row in
                if index > 0 {
                    Divider()
                        .overlay(palette.hairline)
                        .padding(.leading, 61)
                        .padding(.trailing, 20)
                }
                switch row {
                case .tab(let tab):
                    TabRow(tab: tab, asked: asked)
                case .session(let session, let moving):
                    SessionRow(
                        session: session,
                        stacked: navigator.panes.isStacked(session.id),
                        moving: moving,
                        asked: asked
                    )
                }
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
