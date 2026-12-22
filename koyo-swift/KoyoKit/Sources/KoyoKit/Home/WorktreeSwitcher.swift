import KoyoPhone
import KoyoWire
import SwiftUI

/// The worktrees with sessions open, as the home lists them with the session `open` on its screen,
/// on a glass popover at the host popover's measures: under each repository's name its worktrees,
/// each beside its host's glyph and saying what goes on in it, the one showing checked, each
/// switching to itself. Two worktrees of one name are told apart by the repositories they're under
/// and the hosts they're on. The home is read only while it shows.
struct WorktreeSwitcher: View {
    @Environment(\.palette) private var palette
    @Environment(Phone.self) private var phone
    @Environment(Navigator.self) private var navigator
    let open: SessionID
    let current: String
    let choose: (Directory.Place) -> Void

    var body: some View {
        let repos = Directory(phone, shown: navigator.shown, open: open).withSessions
        VStack(alignment: .leading, spacing: 0) {
            ForEach(repos) { repo in
                Text(repo.name)
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(palette.muted)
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
        }
        .popoverList()
    }
}
