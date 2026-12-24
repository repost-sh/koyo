import KoyoPhone
import KoyoWire
import SwiftUI

/// The home's list of repositories and worktrees, a page for each space of the Mac's sidebar in the
/// order its marks show, swiped between sideways as the Mac's sidebar is: it opens on the space the
/// Mac shows and stays on the one swiped to (`Navigator.space`), whichever the Mac shows after, or
/// the one its marks in the bar are dragged to. With no Mac's spaces known it's one page of every
/// repository. The bar floats at the bottom, the spaces' marks in its middle; while no host can be
/// reached, the pages start under what says so (`ConnectionPill`). Kept in its own view so pushing
/// onto `Navigator.stack` never forces the list `ForEach` to re-evaluate on the tap frame.
struct HomeList: View {
    @Environment(\.palette) private var palette
    /// The status bar's bottom, which each page starts under, and the window's width.
    let status: CGFloat
    let screenWidth: CGFloat
    /// What asking each host something last failed with, in the phone's words.
    let failures: [DeviceKey: String]
    /// Told what asking a host something came to: its failure, or nil.
    let asked: (DeviceKey, PhoneFailure?) -> Void
    @Environment(Navigator.self) private var navigator
    @Environment(Phone.self) private var phone

    var body: some View {
        let directory = navigator.directory
        let pages = directory.pages
        let shown = directory.page(swiped: navigator.space)?.id
        let unreached = phone.unreached(phone.hosts).map(Connection.unreached)
        ScrollView(.horizontal) {
            LazyHStack(spacing: 0) {
                ForEach(pages) { page in
                    SpacePage(
                        page: page,
                        status: status,
                        unreached: unreached,
                        failures: failures,
                        asked: asked
                    )
                    .containerRelativeFrame(.horizontal)
                }
            }
            .scrollTargetLayout()
        }
        .scrollTargetBehavior(.paging)
        .scrollIndicators(.hidden)
        .scrollDisabled(pages.count < 2)
        .scrollPosition(
            id: Binding(
                get: { shown },
                set: { swiped in
                    if let swiped, swiped != navigator.space { navigator.space = swiped }
                }
            )
        )
        .ignoresSafeArea(.container, edges: .top)
        .overlay {
            SystemBarBlur()
                .ignoresSafeArea()
        }
        .overlay(alignment: .top) {
            ConnectionPill(connection: unreached, ground: palette.rail)
                .padding(.horizontal, Metrics.Home.side)
        }
        .background(palette.rail)
        .safeAreaBar(edge: .bottom, spacing: 0) {
            HomeBar(marks: marks(of: pages, shown: shown), wide: screenWidth)
        }
        .toolbarVisibility(.hidden, for: .navigationBar)
    }

    /// The marks of `pages`, `shown` a capsule, which show the space they're dragged to; none for
    /// a list of one page.
    private func marks(of pages: [Directory.Page], shown: Directory.Page.Key?) -> SpaceMarks? {
        guard pages.count > 1 else { return nil }
        let marks = pages.map { SpaceMarks.Mark(id: $0.id, name: $0.name, activity: $0.activity) }
        return SpaceMarks(marks: marks, shown: shown) { space in
            withAnimation(.snappy) { navigator.space = space }
        }
    }
}
