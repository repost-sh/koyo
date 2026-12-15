import SwiftUI

/// The zoom space's bottom while it shows the overview, one strip, laid out as one: the overview's
/// own (`OverviewBottom`), the page's repository and the dots; and under it the home's bar,
/// Settings, search, the filter and the host shown, and the eye, which shows the home's list
/// again. It goes as the deck comes, frame by frame (`motion`), as iOS's app switcher shows
/// nothing around its apps; and while the space rests up close or on the deck, `away`, it's gone,
/// touched and said aloud no more, still taking its room, which the overview's pages leave it.
/// What reads the deck stands outside what goes, the one view through all of it, so it reads the
/// deck from before a move begins and follows where the deck goes as the space leaves its rest.
struct SpaceBottom: View {
    let repos: [Directory.Repo]
    let shown: Directory.Repo?
    let motion: SpaceMotion
    let away: Bool
    @State private var searching = false
    @AppStorage(Preferences.homeDisplay) private var display: HomeDisplay
    @Environment(Navigator.self) private var navigator

    var body: some View {
        Group {
            if away {
                strip.hidden()
            } else {
                strip
            }
        }
        .modifier(DeckFade(motion: motion))
    }

    /// The overview's bottom over the home's bar.
    private var strip: some View {
        @Bindable var navigator = navigator
        return VStack(spacing: Metrics.Overview.chromeBottom) {
            OverviewBottom(repos: repos, shown: shown)
            HomeBar(
                query: $navigator.query,
                searching: $searching,
                shown: $navigator.shown,
                display: $display
            )
        }
    }
}

/// What goes as the deck comes: as much of it shows as the deck is away (`SpaceMotion.deck`).
struct DeckFade: ViewModifier {
    let motion: SpaceMotion

    func body(content: Content) -> some View {
        content.opacity(1 - motion.deck)
    }
}
