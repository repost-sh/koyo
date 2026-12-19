import KoyoPhone
import KoyoWire
import SwiftUI

/// A page of the home's list: the space's name, as the Mac calls it, then its repositories in the
/// order the Mac's sidebar lists them (`RepoSection`), or "No projects"; scrolling up and down
/// under the status bar on its own, as the bar floats over its foot.
struct SpacePage: View {
    @Environment(\.palette) private var palette
    let page: Directory.Page
    /// The status bar's height, which the page starts under.
    let status: CGFloat
    /// What asking each host something last failed with, in the phone's words.
    let failures: [DeviceKey: String]
    /// Told what making a session on a host came to: its failure, or nil.
    let made: (DeviceKey, PhoneFailure?) -> Void

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: Metrics.Home.hostSpacing) {
                if let name = page.name {
                    Text(name)
                        .font(Metrics.Home.spaceName)
                        .lineLimit(1)
                        .minimumScaleFactor(0.6)
                        .padding(.leading, Metrics.Home.inset)
                        .padding(.bottom, Metrics.Home.spaceGap - Metrics.Home.hostSpacing)
                        .accessibilityAddTraits(.isHeader)
                        .accessibilityIdentifier("space-\(name)")
                }
                if page.repos.isEmpty {
                    Text(Words.noProjects)
                        .font(Metrics.Home.title)
                        .foregroundStyle(palette.muted)
                        .padding(.leading, Metrics.Home.inset)
                }
                ForEach(page.repos) { repo in
                    RepoSection(repo: repo, failures: failures, made: made)
                }
            }
            .padding(.horizontal, Metrics.Home.side)
            .padding(.top, Metrics.Home.top)
            .padding(.bottom, 24)
        }
        .scrollDismissesKeyboard(.interactively)
        .safeAreaInset(edge: .top, spacing: 0) {
            Color.clear.frame(height: status)
        }
        .scrollEdgeEffectHidden(true, for: .top)
        .scrollEdgeEffectStyle(.soft, for: .bottom)
    }
}
