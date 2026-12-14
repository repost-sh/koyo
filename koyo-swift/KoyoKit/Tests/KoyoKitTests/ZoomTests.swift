import CoreGraphics
import Testing

@testable import KoyoKit

/// The overview and a tab's page as one space: the grid's cards two by two under the header, and
/// the zoom between the page and the grid about the tab's card, following a pinch, giving past
/// either end, and settling on either side.
struct ZoomTests {
    private let grid = OverviewGrid(width: 402, top: 116, bottom: 34)
    private var zoom: Zoom {
        Zoom(
            page: CGRect(x: 0, y: 0, width: 402, height: 874),
            card: grid.picture(at: 0),
            crop: grid.crop
        )
    }

    @Test func cardsSitTwoByTwoUnderEachOtherAtRexsMeasures() {
        let width = (402 - 2 * Metrics.Overview.side - Metrics.Overview.gap) / 2
        #expect(abs(grid.cardWidth - width) < 0.001)
        #expect(abs(grid.cardHeight - width / Metrics.Overview.aspect) < 0.001)
        #expect(
            grid.picture(at: 0).origin
                == CGPoint(x: Metrics.Overview.side, y: 116 + Metrics.Overview.top)
        )
        #expect(
            abs(grid.picture(at: 1).minX - (Metrics.Overview.side + width + Metrics.Overview.gap))
                < 0.001
        )
        #expect(grid.picture(at: 1).minY == grid.picture(at: 0).minY)
        #expect(
            abs(
                grid.picture(at: 2).minY
                    - (116 + Metrics.Overview.top + grid.cardHeight + Metrics.Overview.caption)
            ) < 0.001
        )
        let tall =
            116 + Metrics.Overview.top + 2 * (grid.cardHeight + Metrics.Overview.caption)
            + Metrics.Overview.bottom + 34
        #expect(abs(grid.height(of: 3) - tall) < 0.001)
    }

    @Test func aCardShowsItsPageFromUnderTheHeaderTheFirstLineWhereRexsIs() {
        let line = (116 + Metrics.Page.top - grid.crop) * grid.cardWidth / 402
        #expect(abs(line - Metrics.Overview.miniatureTop) < 0.0001)
        #expect(
            zoom.crop(0) == 0 && zoom.crop(1) == grid.crop && zoom.crop(1.05) == grid.crop
                && zoom.crop(-0.05) == 0
        )
        #expect(abs(zoom.crop(0.5) - grid.crop / 2) < 0.0001)
    }

    @Test func atZeroTheTabsCardIsThePageAndAtOneTheGridStandsAtItsOwnSize() {
        let card = zoom.focus(1)
        #expect(zoom.focus(0) == zoom.page)
        #expect(
            abs(card.minX - zoom.card.minX) < 0.0001 && abs(card.minY - zoom.card.minY) < 0.0001
        )
        #expect(
            abs(card.width - zoom.card.width) < 0.0001
                && abs(card.height - zoom.card.height) < 0.0001
        )
        #expect(abs(zoom.scale(0) - 402 / grid.cardWidth) < 0.0001 && zoom.scale(1) == 1)
        for at in 1...2 {
            let placed = zoom.place(grid.picture(at: at), at: 1)
            #expect(
                abs(placed.minX - grid.picture(at: at).minX) < 0.0001
                    && abs(placed.minY - grid.picture(at: at).minY) < 0.0001
            )
        }
    }

    @Test func neighboursStayAroundTheTabsCardAtTheGridsScaleAndRowsUnderItClearIt() {
        let right = zoom.place(grid.picture(at: 1), at: 0)
        #expect(abs(right.minX - (402 + Metrics.Overview.gap * zoom.scale(0))) < 0.0001)
        #expect(abs(right.width - 402) < 0.0001)
        let under = zoom.place(grid.picture(at: 2), at: 0)
        #expect(under.minY > zoom.page.maxY)
        let halfway = zoom.place(grid.picture(at: 2), at: 0.5)
        #expect(halfway.minY > zoom.focus(0.5).maxY)
    }

    @Test func upCloseThePageShowsNothingOfTheOverview() {
        for count in 1...6 {
            for focus in 0..<count {
                let zoom = Zoom(
                    page: CGRect(x: 0, y: 0, width: 402, height: 874),
                    card: grid.picture(at: focus),
                    crop: grid.crop
                )
                for other in 0..<count where other != focus {
                    let placed = zoom.place(grid.picture(at: other), at: 0)
                    #expect(
                        !placed.intersects(zoom.page),
                        "card \(other) shows on the page of \(focus)"
                    )
                    let caption = placed.maxY + Metrics.Overview.captionInset.height * zoom.scale(0)
                    #expect(
                        caption >= zoom.page.maxY || placed.maxX <= 0
                            || placed.minX >= zoom.page.maxX || placed.maxY <= zoom.page.minY
                    )
                }
            }
        }
        #expect(Zoom.caption(ringed: true, at: 0) == 0)
        #expect(Zoom.caption(ringed: true, at: 0.25) == 0)
        #expect(Zoom.caption(ringed: true, at: 1) == 1)
        #expect(Zoom.caption(ringed: false, at: 0) == 1)
        #expect(
            Zoom.ring(at: 0) == 0 && Zoom.ring(at: 1) == 1 && Zoom.ring(at: 0.5) < 0.5
                && Zoom.ring(at: 1.05) == 1
        )
        #expect(
            Zoom.strip(at: 0) == 1 && Zoom.strip(at: 0.2) == 0.5 && Zoom.strip(at: 0.4) == 0
                && Zoom.strip(at: 1) == 0
        )
    }

    @Test func aPinchMovesTheZoomWithTheFingersAndSettlesPastItsThresholds() {
        #expect(zoom.progress(pinch: 1, from: 0) == 0)
        #expect(abs(zoom.progress(pinch: 1 / zoom.pageScale, from: 0) - 1) < 0.0001)
        #expect(zoom.progress(pinch: 1, from: 1) == 1)
        #expect(abs(zoom.progress(pinch: zoom.pageScale, from: 1)) < 0.0001)
        #expect(
            zoom.progressVelocity(pinch: -1, from: 0) > 0
                && zoom.progressVelocity(pinch: 1, from: 1) < 0
        )
        #expect(Zoom.settles(pinch: 0.8, from: 0) == 1)
        #expect(Zoom.settles(pinch: 0.9, from: 0) == 0)
        #expect(Zoom.settles(pinch: 1.2, from: 1) == 0)
        #expect(Zoom.settles(pinch: 1.1, from: 1) == 1)
    }

    @Test func pastEitherEndThePinchGivesLessAndLessAndNeverFar() {
        let beyond = Zoom.stretch / (zoom.pageScale - 1)
        let closed = [0.3, 0.2, 0.1, 0.01].map { zoom.progress(pinch: $0, from: 0) }
        #expect(closed.allSatisfy { $0 > 1 && $0 < 1 + beyond })
        #expect(zip(closed, closed.dropFirst()).allSatisfy { $0 < $1 })
        let near = zoom.progress(pinch: 0.99 / zoom.pageScale, from: 0) - 1
        #expect(abs(near - 0.01 / (zoom.pageScale - 1)) < 0.001)
        let opened = [1.2, 2, 4, 40].map { zoom.progress(pinch: zoom.pageScale * $0, from: 1) }
        #expect(opened.allSatisfy { $0 < 0 && $0 > -beyond * zoom.pageScale })
        #expect(zip(opened, opened.dropFirst()).allSatisfy { $0 > $1 })
    }
}
