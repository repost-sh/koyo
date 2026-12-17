import KoyoPhone
import KoyoWire
import SwiftUI

/// A repository's page of the zoom space, `size` large (`RepoCanvas`), the zoom about the tab's
/// card drawn as one transform over it (`Zoomed`): at rest on the overview, a page taller than the
/// view scrolls up and down, a scroll view in the pages' own, which takes a drag across. Its cards
/// are laid out on the whole screen, leaving room at the top for the status bar and at the bottom
/// for the overview's chrome, under `TabSpace`'s always-present top and bottom `EdgeBlur`s; only
/// those in the band in sight are drawn, the band moving in quarters of the view as it scrolls. Up
/// close it rests on the tab's page.
struct RepoPage: View {
    let repo: Directory.Repo
    let size: CGSize
    let zoom: Zoom?
    let context: CardContext
    let folded: Set<String>
    /// How tall its name stands.
    let title: CGFloat
    let failures: [DeviceKey: String]
    let made: (DeviceKey, PhoneFailure?) -> Void
    /// Where the page is scrolled to, in the screen's terms; told how far it's dragged up from its
    /// top once it comes to rest, and how tall its name stands.
    @Binding var scroll: ScrollPosition
    let rested: (CGFloat) -> Void
    let measured: (CGFloat) -> Void
    let open: (Session) -> Void
    let close: (Session) -> Void
    /// How many quarters of the view the page is scrolled down.
    @State private var band = 0

    var body: some View {
        let grid = OverviewGrid.page(of: repo, in: context, title: title, folded: folded)
        let tall = max(size.height, grid.height)
        let quarter = max(1, size.height / 4)
        ScrollView(.vertical) {
            Zoomed(
                motion: context.motion,
                zoom: zoom,
                content: RepoCanvas(
                    repo: repo,
                    grid: grid,
                    zoom: zoom,
                    context: context,
                    folded: folded,
                    window: CGRect(
                        x: 0,
                        y: CGFloat(band - 1) * quarter,
                        width: size.width,
                        height: size.height + 2 * quarter
                    ),
                    failures: failures,
                    made: made,
                    measured: measured,
                    open: open,
                    close: close
                )
            )
            .frame(width: size.width, height: size.height, alignment: .topLeading)
            .frame(width: size.width, height: tall, alignment: .topLeading)
        }
        .scrollPosition($scroll)
        .onScrollGeometryChange(for: Int.self) { geometry in
            Int((geometry.contentOffset.y / quarter).rounded(.down))
        } action: { _, now in
            band = now
        }
        .onScrollGeometryChange(for: CGFloat.self) { geometry in
            max(0, geometry.contentOffset.y)
        } action: { _, now in
            if context.touchable { rested(now) }
        }
        .onScrollPhaseChange { _, phase, scrolled in
            guard phase == .idle else { return }
            rested(max(0, scrolled.geometry.contentOffset.y))
        }
        .scrollDisabled(!context.touchable)
        .scrollDismissesKeyboard(.interactively)
        .scrollIndicators(.hidden)
        .scrollBounceBehavior(.basedOnSize, axes: .vertical)
        .scrollEdgeEffectHidden(true, for: .all)
    }
}
