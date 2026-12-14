import KoyoWire
import SwiftUI

/// A worktree with sessions open: its name, as Rex names it (the header's `⌄` says which project
/// it's of), a `+` that makes another session or worktree there, and a chevron that folds the card
/// of its sessions away. Held, a worktree that isn't the main checkout offers Delete Worktree.
struct WorktreeSection: View {
    let place: Directory.Place
    let project: Project?
    @Binding var folded: Bool
    let made: (PhoneFailure?) -> Void
    @Environment(Navigator.self) private var navigator

    var body: some View {
        VStack(alignment: .leading, spacing: Metrics.Home.worktreeGap) {
            HStack(spacing: 0) {
                FittedTitle(title: place.name, titleStyle: AnyShapeStyle(Palette.muted))
                    .font(Metrics.Home.worktree)
                Spacer()
                Menu {
                    Button(Words.makeTerminal, systemImage: SessionKind.terminal.symbol) {
                        Task { made(await navigator.makeTerminal(in: place.worktree)) }
                    }
                    Button(Words.makeChat, systemImage: SessionKind.chat.symbol) {
                        Task { made(await navigator.makeChat(in: place.worktree)) }
                    }
                    if let project, let checkout = project.base(near: place.worktree.host) {
                        Divider()
                        Button(Words.newWorktree, systemImage: "arrow.triangle.branch") {
                            navigator.newWorktree(of: project, from: checkout)
                        }
                    }
                } label: {
                    Image(systemName: "plus.circle")
                        .font(Metrics.Home.plus)
                        .frame(width: Metrics.Home.worktreeButton, height: 40)
                        .contentShape(.rect)
                }
                .accessibilityLabel(Words.newSession)
                .accessibilityIdentifier("new-\(place.project)-\(place.name)")
                Button {
                    withAnimation(.snappy) { folded.toggle() }
                } label: {
                    Image(systemName: "chevron.down")
                        .font(Metrics.Home.fold)
                        .rotationEffect(.degrees(folded ? -90 : 0))
                        .frame(width: Metrics.Home.worktreeButton, height: 40)
                        .contentShape(.rect)
                }
                .accessibilityLabel(folded ? Words.expand : Words.collapse)
            }
            .foregroundStyle(Palette.muted)
            .padding(.leading, Metrics.Home.inset - 0.7)
            .padding(.trailing, Metrics.Home.worktreeTrailing)
            .contextMenu {
                if !place.worktree.main, let checkout = project?.checkout(on: place.worktree.host) {
                    Button(Words.deleteWorktree, systemImage: "trash", role: .destructive) {
                        navigator.deleteWorktree(place.worktree, of: checkout)
                    }
                }
            }
            if let said = place.worktree.said {
                ContainerLine(said: said, failed: place.worktree.container == .failed)
                    .padding(.leading, Metrics.Home.inset)
            }
            if !folded, !place.sessions.isEmpty {
                VStack(spacing: 0) {
                    ForEach(Array(place.sessions.enumerated()), id: \.element.id) {
                        index,
                        session in
                        if index > 0 {
                            Divider()
                                .overlay(Palette.hairline)
                                .padding(.leading, 61)
                                .padding(.trailing, 20)
                        }
                        SessionRow(session: session)
                    }
                }
                .card(cornerRadius: Metrics.Home.corners)
            }
        }
    }
}

/// What the Mac's row says of a worktree's container in Cloud: the step of its making under way,
/// beside a spinner, or the one that failed, beside its X.
private struct ContainerLine: View {
    let said: String
    let failed: Bool

    var body: some View {
        Group {
            if failed {
                Label(said, systemImage: "xmark.circle")
                    .foregroundStyle(Palette.failed)
            } else {
                Standing(words: said, working: true)
                    .foregroundStyle(Palette.muted)
            }
        }
        .font(.footnote)
    }
}
