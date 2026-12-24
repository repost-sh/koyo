import KoyoPhone
import KoyoWire
import SwiftUI

/// A page of the home's list: the space's name, as the Mac calls it, with what the list keeps at
/// the end of its line (`HomeFilter`), then its repositories in the
/// order the Mac's sidebar lists them (`RepoSection`), or "No projects"; scrolling up and down
/// under the status bar on its own, as the bar floats over its foot.
struct SpacePage: View {
    @Environment(\.palette) private var palette
    let page: Directory.Page
    /// The status bar's height, which the page starts under.
    let status: CGFloat
    /// What floats over the top of the list while no host can be reached, whose room the page keeps
    /// over what it lists.
    let unreached: Connection?
    /// What asking each host something last failed with, in the phone's words.
    let failures: [DeviceKey: String]
    /// Told what asking a host something came to: its failure, or nil.
    let asked: (DeviceKey, PhoneFailure?) -> Void

    var body: some View {
        ScrollView {
            VStack(spacing: 0) {
                ConnectionPill(connection: unreached).hidden()
                LazyVStack(alignment: .leading, spacing: Metrics.Home.hostSpacing) {
                    HStack(spacing: 0) {
                        if let name = page.name {
                            Text(name)
                                .font(Metrics.Home.spaceName)
                                .lineLimit(1)
                                .minimumScaleFactor(0.6)
                                .accessibilityAddTraits(.isHeader)
                                .accessibilityIdentifier("space-\(name)")
                        }
                        Spacer(minLength: 0)
                        HomeFilter()
                    }
                    .padding(.leading, Metrics.Home.inset)
                    .padding(.bottom, Metrics.Home.spaceGap - Metrics.Home.hostSpacing)
                    if page.repos.isEmpty {
                        Text(Words.noProjects)
                            .font(Metrics.Home.title)
                            .foregroundStyle(palette.muted)
                            .padding(.leading, Metrics.Home.inset)
                    }
                    ForEach(page.repos) { repo in
                        RepoSection(repo: repo, failures: failures, asked: asked)
                    }
                }
            }
            .padding(.horizontal, Metrics.Home.side)
            .padding(.top, Metrics.Home.top)
            .padding(.bottom, 24)
        }
        .safeAreaInset(edge: .top, spacing: 0) {
            Color.clear.frame(height: status)
        }
        .scrollEdgeEffectHidden(true, for: .top)
        .scrollEdgeEffectStyle(.soft, for: .bottom)
    }
}
