import KoyoPhone
import KoyoWire
import SwiftUI

/// A worktree's name as it heads its sessions, one view on the home's list and on the overview's
/// page alike, so the eye switching between them moves nothing: the badge of the machine it lives
/// on, in a column of its own under the repository's name, where the rows' badges stand, and its
/// name after it, as Rex names it; what goes on in it that the rows
/// under it don't say, all of it while they're folded away; a `+` that makes another session or worktree there, and a
/// chevron that folds its sessions away, in both. Held, a worktree that isn't the main checkout
/// offers Delete Worktree.
struct WorktreeHeader: View {
    let place: Directory.Place
    let project: Project
    /// Told what making a session there came to: its failure, or nil.
    let made: (PhoneFailure?) -> Void
    @Environment(Navigator.self) private var navigator

    var body: some View {
        let folded = navigator.folded.contains(place.id)
        HStack(spacing: 0) {
            HostBadge(host: place.host)
                .frame(width: Metrics.Home.badge.width, alignment: .leading)
                .padding(.trailing, Metrics.Home.hostNameGap)
            FittedTitle(title: place.name, titleStyle: AnyShapeStyle(Palette.muted))
                .font(Metrics.Home.worktree)
                .accessibilityAddTraits(.isHeader)
                .accessibilityIdentifier("section-\(place.name)")
            ActivitySign(activity: folded ? place.activity : place.untold)
                .padding(.leading, Metrics.Sign.lead)
            Spacer()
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
            Button {
                withAnimation(.snappy) {
                    if folded {
                        navigator.folded.remove(place.id)
                    } else {
                        navigator.folded.insert(place.id)
                    }
                }
            } label: {
                Image(systemName: "chevron.down")
                    .font(Metrics.Home.fold)
                    .rotationEffect(.degrees(folded ? -90 : 0))
                    .frame(width: Metrics.Home.worktreeButton, height: Metrics.Home.worktreeRow)
                    .contentShape(.rect)
            }
            .accessibilityLabel(folded ? Words.expand : Words.collapse)
        }
        .foregroundStyle(Palette.muted)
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
}
