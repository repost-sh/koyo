import KoyoPhone
import KoyoWire
import SwiftUI

/// A worktree's name as it heads its sessions on the home's list: the badge of the machine it
/// lives on, in a column of its own under the repository's name, where the rows' badges stand, and
/// its name after it, as Rex names it; what goes on in it that the rows under it don't say, all of
/// it while they're folded away; a `+` that makes another session or worktree there, and a chevron
/// that folds its sessions away, as a tap on its name does, while it has any. Held, a worktree that isn't the main
/// checkout offers Delete Worktree.
struct WorktreeHeader: View {
    @Environment(\.palette) private var palette
    let place: Directory.Place
    let project: Project
    /// Told what making a session there came to: its failure, or nil.
    let made: (PhoneFailure?) -> Void
    @Environment(Navigator.self) private var navigator

    var body: some View {
        let folds = !place.rows.isEmpty
        let folded = navigator.folded.contains(place.id)
        HStack(spacing: 0) {
            if folds {
                Button(action: fold) { heading(folded: folded) }
                    .buttonStyle(.plain)
                    .accessibilityHint(folded ? Words.expand : Words.collapse)
            } else {
                heading(folded: false)
            }
            Menu {
                Button(Words.makeTerminal, systemImage: SessionKind.terminal.symbol) {
                    Task { made(await navigator.makeTerminal(in: place.worktree)) }
                }
                Button(Words.makeChat, systemImage: SessionKind.chat.symbol) {
                    Task { made(await navigator.makeChat(in: place.worktree)) }
                }
                if let checkout = project.base(near: place.worktree.host) {
                    Divider()
                    Button(Words.newWorktree, systemImage: "arrow.triangle.branch") {
                        navigator.newWorktree(of: project, from: checkout)
                    }
                }
            } label: {
                Image(systemName: "plus.circle")
                    .font(Metrics.Home.plus)
                    .frame(width: Metrics.Home.worktreeButton, height: Metrics.Home.worktreeRow)
                    .contentShape(.rect)
            }
            .accessibilityLabel(Words.newSession)
            .accessibilityIdentifier("new-\(place.project)-\(place.name)")
            if folds {
                Button(action: fold) {
                    FoldChevron(folded: folded)
                        .frame(width: Metrics.Home.worktreeButton, height: Metrics.Home.worktreeRow)
                        .contentShape(.rect)
                }
                .accessibilityLabel(folded ? Words.expand : Words.collapse)
            } else {
                Color.clear
                    .frame(width: Metrics.Home.worktreeButton, height: Metrics.Home.worktreeRow)
            }
        }
        .foregroundStyle(palette.muted)
        .padding(.leading, Metrics.Home.inset)
        .padding(.trailing, Metrics.Home.worktreeTrailing)
        .contextMenu {
            if !place.worktree.main, let checkout = project.checkout(on: place.worktree.host) {
                Button(Words.deleteWorktree, systemImage: "trash", role: .destructive) {
                    navigator.deleteWorktree(place.worktree, of: checkout)
                }
            }
        }
    }

    /// Its host's badge, its name and what goes on in it that nothing under it says.
    private func heading(folded: Bool) -> some View {
        HStack(spacing: 0) {
            HostBadge(host: place.host)
                .frame(width: Metrics.Home.badge.width, alignment: .leading)
                .padding(.trailing, Metrics.Home.hostNameGap)
            FittedTitle(title: place.name, titleStyle: AnyShapeStyle(palette.muted))
                .font(Metrics.Home.worktree)
                .accessibilityAddTraits(.isHeader)
                .accessibilityIdentifier("section-\(place.name)")
            ActivitySign(activity: folded ? place.activity : place.untold)
                .padding(.leading, Metrics.Sign.lead)
            Spacer(minLength: 0)
        }
        .frame(height: Metrics.Home.worktreeRow)
        .contentShape(.rect)
    }

    /// Folds its sessions away, or brings them back.
    private func fold() {
        withAnimation(.snappy) { navigator.folded.formSymmetricDifference([place.id]) }
    }
}
