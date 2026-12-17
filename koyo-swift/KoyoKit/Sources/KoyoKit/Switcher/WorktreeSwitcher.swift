import KoyoWire
import SwiftUI

/// The worktrees with sessions open, on a glass popover at the host popover's measures: under each
/// repository's name its worktrees, each beside its host's glyph and saying what goes on in it, the one showing checked, each
/// switching to itself; then every session, in the overview. Two worktrees of one name are told
/// apart by the repositories they're under and the hosts they're on.
struct WorktreeSwitcher: View {
    let repos: [Directory.Repo]
    let current: String
    let choose: (Directory.Place) -> Void
    let overview: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(repos) { repo in
                Text(repo.name)
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(Palette.muted)
                    .padding(.top, 8)
                    .accessibilityAddTraits(.isHeader)
                ForEach(repo.places) { place in
                    Button {
                        choose(place)
                    } label: {
                        PopoverRow(
                            glyph: PopoverGlyph(symbol: place.host.glyph),
                            title: HStack(spacing: Metrics.Sign.lead) {
                                FittedTitle(title: place.name)
                                ActivitySign(activity: place.activity)
                            },
                            picked: place.id == current
                        )
                    }
                    .accessibilityLabel("\(place.name), \(place.host.name)")
                    .accessibilityValue(Words.activity(place.activity) ?? "")
                    .accessibilityAddTraits(place.id == current ? .isSelected : [])
                    .accessibilityIdentifier("worktree-\(repo.name)-\(place.name)")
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
