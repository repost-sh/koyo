import SwiftUI

/// A host's worktrees with sessions open, on a glass popover at the host popover's measures: under
/// each project's name its worktrees, the one showing checked, each switching to itself; then every
/// session, in the overview. Two worktrees of one name are told apart by the projects they're under.
struct WorktreeSwitcher: View {
    let host: Directory.Host
    let current: String
    let choose: (Directory.Place) -> Void
    let overview: () -> Void

    /// The host's worktrees by project, in the order the home lists them.
    private var projects: [(name: String, places: [Directory.Place])] {
        host.places.reduce(into: []) { projects, place in
            if let at = projects.firstIndex(where: { $0.name == place.project }) {
                projects[at].places.append(place)
            } else {
                projects.append((place.project, [place]))
            }
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(projects, id: \.name) { project in
                Text(project.name)
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(Palette.muted)
                    .padding(.top, 8)
                    .accessibilityAddTraits(.isHeader)
                ForEach(project.places) { place in
                    Button {
                        choose(place)
                    } label: {
                        PopoverRow(
                            glyph: PopoverGlyph(symbol: "arrow.triangle.branch"),
                            title: FittedTitle(title: place.name),
                            picked: place.id == current
                        )
                    }
                    .accessibilityAddTraits(place.id == current ? .isSelected : [])
                    .accessibilityIdentifier("worktree-\(project.name)-\(place.name)")
                }
            }
            Divider()
                .padding(.vertical, Metrics.Overview.popoverDivider)
            Button(action: overview) {
                PopoverRow(
                    glyph: PopoverGlyph(symbol: "square.grid.2x2"),
                    title: Text(Words.allSessions)
                )
            }
            .accessibilityIdentifier("all-sessions")
        }
        .popoverList()
    }
}
