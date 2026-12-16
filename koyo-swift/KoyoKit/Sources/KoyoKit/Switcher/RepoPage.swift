import KoyoPhone
import KoyoWire
import SwiftUI

/// A repository's page of the zoom space, `size` large (`RepoCanvas`), the zoom about the tab's
/// card drawn as one transform over it (`Zoomed`): at rest on the overview, a page taller than the
/// view scrolls up and down, a scroll view in the pages' own, which takes a drag across. Clear bars
/// as tall as the status bar and as the overview's bottom stand over its top and bottom, so its
/// cards scroll under iOS's soft edges there, as a chat's timeline does under its header and
/// composer, and clear of the bottom once scrolled to their end. Its cards are laid out on the
/// whole screen, the bars' room taken off where the page is drawn and scrolled, so a card stands
/// where it would with no bars; only those in the band in sight are drawn, the band moving in
/// quarters of the view as it scrolls. Up close it rests on the tab's page.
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
    /// Where the page is scrolled to, in the screen's terms, the bars' room left out; told how
    /// far it's dragged up from its top once it comes to rest, and how tall its name stands.
    @Binding var scroll: ScrollPosition
    let rested: (CGFloat) -> Void
    let measured: (CGFloat) -> Void
    let open: (Session) -> Void
    let close: (Session) -> Void
    /// The room the bars take at the scroll view's top and bottom, as it lays them out; and how
    /// many quarters of the view the page is scrolled down.
    @State private var bars = EdgeInsets()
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
            .offset(y: -bars.top)
            .frame(
                width: size.width,
                height: max(0, tall - bars.top - bars.bottom),
                alignment: .topLeading
            )
        }
        .safeAreaBar(edge: .top, spacing: 0) {
            Color.clear.frame(height: context.status)
        }
        .safeAreaBar(edge: .bottom, spacing: 0) {
            Color.clear.frame(height: context.chrome)
        }
        .scrollPosition(dragged)
        .onScrollGeometryChange(for: EdgeInsets.self, of: \.contentInsets) { _, now in
            bars = now
        }
        .onScrollGeometryChange(for: Int.self) { geometry in
            Int(((geometry.contentOffset.y + geometry.contentInsets.top) / quarter).rounded(.down))
        } action: { _, now in
            band = now
        }
        .onScrollGeometryChange(for: CGFloat.self) { geometry in
            max(0, geometry.contentOffset.y + geometry.contentInsets.top)
        } action: { _, now in
            if context.touchable { rested(now) }
        }
        .onScrollPhaseChange { _, phase, scrolled in
            guard phase == .idle else { return }
            rested(max(0, scrolled.geometry.contentOffset.y + scrolled.geometry.contentInsets.top))
        }
        .scrollDisabled(!context.touchable)
        .scrollDismissesKeyboard(.interactively)
        .scrollIndicators(.hidden)
        .scrollBounceBehavior(.basedOnSize, axes: .vertical)
        .scrollEdgeEffectHidden(context.upClose, for: .vertical)
        .scrollEdgeEffectStyle(.soft, for: .vertical)
    }

    /// Where the page is scrolled to, as the scroll view takes it: a point dragged up in the
    /// screen's terms is the scroll view's offset less the top bar's room.
    private var dragged: Binding<ScrollPosition> {
        Binding(
            get: {
                guard let point = scroll.point else { return scroll }
                return ScrollPosition(y: point.y - bars.top)
            },
            set: { now in
                let taken = now.point.map { ScrollPosition(y: $0.y + bars.top) } ?? now
                if taken != scroll { scroll = taken }
            }
        )
    }
}
