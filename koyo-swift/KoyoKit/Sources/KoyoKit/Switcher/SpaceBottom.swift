import SwiftUI

/// The zoom space's bottom while it shows the overview, one strip, laid out as one: the overview's
/// own (`OverviewBottom`), the page's repository and the dots; and under it the home's bar,
/// Settings, search, the filter and the host shown, and the eye, which shows the home's list
/// again. `EdgeBlurChrome` hosts the home's bar inside `UIScrollEdgeElementContainerInteraction`
/// so the grid gets an always-present bottom blur while keeping `OverviewBottom` outside the
/// interaction so its label and page dots never dim over dark cards. It goes as the deck comes,
/// frame by frame (`motion`), and while the space rests up close or on the deck (`away`) it hides
/// while keeping its measured height for the overview's layout.
struct SpaceBottom: View {
    let repos: [Directory.Repo]
    let shown: Directory.Repo?
    let motion: SpaceMotion
    let bottomInset: CGFloat
    let away: Bool
    let onHeight: (CGFloat) -> Void
    @AppStorage(Preferences.homeDisplay) private var display: HomeDisplay
    @Environment(Navigator.self) private var navigator

    var body: some View {
        EdgeBlurChrome(
            spacing: Metrics.Overview.chromeBottom,
            bottomInset: bottomInset,
            showBottomBlur: !away && !(navigator.searching && motion.keyboardUp),
            onHeight: onHeight
        ) {
            if !navigator.searching {
                OverviewBottom(repos: repos, shown: shown)
                    .opacity(away ? 0 : 1)
                    .accessibilityHidden(away)
            }
        } bar: {
            HomeBar(display: $display, keyboardUp: navigator.searching && motion.keyboardUp)
                .opacity(away ? 0 : 1)
                .accessibilityHidden(away)
        }
        .ignoresSafeArea()
        .modifier(DeckFade(motion: motion))
    }
}

/// What goes as the deck comes: as much of it shows as the deck is away (`SpaceMotion.deck`).
struct DeckFade: ViewModifier {
    let motion: SpaceMotion

    func body(content: Content) -> some View {
        content.opacity(1 - motion.deck)
    }
}
