import KoyoPhone
import KoyoWire
import SwiftUI

/// A repository on the home's list, headed by its name and its menu (`RepoTitle`), a tap on its
/// name folding its worktrees away under it and bringing them back, as the Mac's sidebar does;
/// then, unless they're folded away, each of its worktrees listed, on every host, or "No sessions"
/// while the filter keeps none of them.
struct RepoSection: View {
    @Environment(\.palette) private var palette
    let repo: Directory.Repo
    /// What asking each host something last failed with, in the phone's words.
    let failures: [DeviceKey: String]
    /// Told what asking a host something came to: its failure, or nil.
    let asked: (DeviceKey, PhoneFailure?) -> Void
    @Environment(Navigator.self) private var navigator

    var body: some View {
        VStack(alignment: .leading, spacing: Metrics.Home.hostGap) {
            RepoTitle(repo: repo, failures: failures, made: asked)
            if !navigator.foldedRepos.contains(repo.id) {
                worktrees
            }
        }
    }

    /// Each of its worktrees listed, or "No sessions".
    @ViewBuilder private var worktrees: some View {
        Group {
            if repo.places.isEmpty {
                Text(Words.noSessions)
                    .font(Metrics.Home.title)
                    .foregroundStyle(palette.muted)
                    .padding(.leading, Metrics.Home.inset)
                    .padding(.top, Metrics.Home.emptyTop)
            }
            ForEach(repo.places) { place in
                WorktreeSection(place: place, project: repo.project, asked: asked)
            }
        }
        .transition(.opacity)
    }
}
