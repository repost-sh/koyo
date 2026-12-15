import SwiftUI

/// The overview's own bottom: the page's repository and a dot for each page.
struct OverviewBottom: View {
    let repos: [Directory.Repo]
    /// The page the space stands on.
    let shown: Directory.Repo?

    var body: some View {
        VStack(spacing: 0) {
            if let shown {
                Text(shown.name)
                    .font(Metrics.Overview.worktree)
                    .accessibilityIdentifier("switcher-project")
            }
            PageDots(count: repos.count, at: repos.firstIndex { $0.id == shown?.id } ?? 0)
                .padding(.top, Metrics.Overview.dotTop)
        }
    }
}
