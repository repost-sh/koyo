import KoyoWire
import SwiftUI

/// Where a tab's sessions work: the branch and the folder, held to copy them; the branch's pull
/// request, which a touch opens; what there is to push or pull; and what's changed there.
struct WorktreeInfo: View {
    let worktree: Worktree
    /// What its host last said of the checkout; nil until it does, and while it can't.
    let checkout: Checkout?

    var body: some View {
        Section {
            InfoRow(symbol: "arrow.triangle.branch", says: worktree.head.shown)
                .copies(worktree.head.shown)
            InfoRow(symbol: "folder", says: folder)
                .copies(worktree.path)
            if let checkout {
                if let pull = checkout.pullRequest {
                    PullRequestRow(pull: pull)
                }
                if let next = checkout.next {
                    InfoRow(symbol: next.kind.symbol, says: next.says)
                }
                ChangesRow(checkout: checkout)
            }
        }
    }

    private var folder: String {
        worktree.main
            ? Words.mainCheckout : URL(filePath: worktree.path).lastPathComponent
    }
}

/// The branch's pull request: its number and title, and how it stands.
private struct PullRequestRow: View {
    @Environment(\.palette) private var palette
    let pull: Checkout.PullRequest

    var body: some View {
        Link(destination: pull.url) {
            InfoRow(symbol: "arrow.triangle.pull", says: pull.says) {
                Text(pull.stands)
                    .font(.subheadline)
                    .foregroundStyle(color)
            }
        }
        .foregroundStyle(.primary)
        .listRowBackground(palette.card)
        .accessibilityIdentifier("info-pull-request")
    }

    private var color: Color {
        switch pull.state {
        case .open: palette.added
        case .draft: palette.muted
        case .merged: .purple
        case .closed: palette.removed
        }
    }
}

/// How many files changed, and the lines they add and remove.
private struct ChangesRow: View {
    @Environment(\.palette) private var palette
    let checkout: Checkout

    var body: some View {
        InfoRow(symbol: "plus.forwardslash.minus", says: checkout.changes) {
            HStack(spacing: 8) {
                if checkout.added > 0 {
                    Text("+\(checkout.added)").foregroundStyle(palette.added)
                }
                if checkout.removed > 0 {
                    Text("−\(checkout.removed)").foregroundStyle(palette.removed)
                }
            }
            .font(.subheadline)
            .monospacedDigit()
        }
        .accessibilityIdentifier("info-changes")
    }
}

extension Checkout.Next.Kind {
    fileprivate var symbol: String {
        switch self {
        case .publish, .push: "arrow.up"
        case .pull: "arrow.down"
        case .diverged: "arrow.up.arrow.down"
        case .createPullRequest: "arrow.triangle.pull"
        }
    }
}

extension View {
    /// Held, offers to copy `text`.
    fileprivate func copies(_ text: String) -> some View {
        contextMenu {
            Button(Words.copy, systemImage: "doc.on.doc") { UIPasteboard.general.string = text }
        }
    }
}
