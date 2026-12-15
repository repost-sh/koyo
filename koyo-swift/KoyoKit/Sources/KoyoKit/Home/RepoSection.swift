import KoyoPhone
import KoyoWire
import SwiftUI

/// A repository on the home's list, headed by its name and its menu (`RepoTitle`); then each of its
/// worktrees with sessions open, on every host, and those whose container is being made, or
/// "No sessions".
struct RepoSection: View {
    let repo: Directory.Repo
    /// What asking each host something last failed with, in the phone's words.
    let failures: [DeviceKey: String]
    /// Told what making a session on a host came to: its failure, or nil.
    let made: (DeviceKey, PhoneFailure?) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: Metrics.Home.hostGap) {
            RepoTitle(repo: repo, failures: failures, made: made)
            if repo.places.isEmpty, repo.making.isEmpty {
                Text(Words.noSessions)
                    .font(Metrics.Home.title)
                    .foregroundStyle(Palette.muted)
                    .padding(.leading, Metrics.Home.inset)
                    .padding(.top, Metrics.Home.emptyTop)
            }
            ForEach(repo.places + repo.making) { place in
                WorktreeSection(place: place, project: repo.project) { failed in
                    made(place.host.key, failed)
                }
            }
        }
    }
}
