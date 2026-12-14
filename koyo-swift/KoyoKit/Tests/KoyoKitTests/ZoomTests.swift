import CoreGraphics
import Testing
@testable import KoyoKit

/// The overview and a tab's page as one space: the grid's cards two by two, and the zoom between
/// the page and the grid about the tab's card, following a pinch and settling on either side.
struct ZoomTests {
    private let grid = OverviewGrid(width: 402)
    private var zoom: Zoom { Zoom(page: CGRect(x: 0, y: 0, width: 402, height: 700), card: grid.picture(at: 0)) }

    @Test func cardsSitTwoByTwoUnderEachOtherAtRexsMeasures() {
        let width = (402 - 2 * Metrics.Overview.side - Metrics.Overview.gap) / 2
        #expect(abs(grid.cardWidth - width) < 0.001)
        #expect(abs(grid.cardHeight - width / Metrics.Overview.aspect) < 0.001)
        #expect(grid.picture(at: 0).origin == CGPoint(x: Metrics.Overview.side, y: Metrics.Overview.top))
        #expect(abs(grid.picture(at: 1).minX - (Metrics.Overview.side + width + Metrics.Overview.gap)) < 0.001)
        #expect(grid.picture(at: 1).minY == grid.picture(at: 0).minY)
        #expect(abs(grid.picture(at: 2).minY - (Metrics.Overview.top + grid.cardHeight + Metrics.Overview.caption)) < 0.001)
        #expect(abs(grid.height(of: 3) - (Metrics.Overview.top + 2 * (grid.cardHeight + Metrics.Overview.caption) + Metrics.Overview.bottom)) < 0.001)
    }

    @Test func atZeroTheTabsCardIsThePageAndAtOneTheGridStandsAtItsOwnSize() {
        #expect(zoom.focus(0) == zoom.page && zoom.focus(1) == zoom.card)
        #expect(abs(zoom.scale(0) - 402 / grid.cardWidth) < 0.0001 && zoom.scale(1) == 1)
        for at in 1...2 {
            let placed = zoom.place(grid.picture(at: at), at: 1)
            #expect(abs(placed.minX - grid.picture(at: at).minX) < 0.0001 && abs(placed.minY - grid.picture(at: at).minY) < 0.0001)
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
                let zoom = Zoom(page: CGRect(x: 0, y: 0, width: 402, height: 700), card: grid.picture(at: focus))
                for other in 0..<count where other != focus {
                    let placed = zoom.place(grid.picture(at: other), at: 0)
                    #expect(!placed.intersects(zoom.page), "card \(other) shows on the page of \(focus)")
                    let caption = placed.maxY + Metrics.Overview.captionInset.height * zoom.scale(0)
                    #expect(caption >= zoom.page.maxY || placed.maxX <= 0 || placed.minX >= zoom.page.maxX || placed.maxY <= zoom.page.minY)
                }
            }
        }
        #expect(Zoom.caption(ringed: true, at: 0) == 0)
        #expect(Zoom.caption(ringed: true, at: 0.25) == 0)
        #expect(Zoom.caption(ringed: true, at: 1) == 1)
        #expect(Zoom.caption(ringed: false, at: 0) == 1)
        #expect(Zoom.ring(at: 0) == 0 && Zoom.ring(at: 1) == 1 && Zoom.ring(at: 0.5) < 0.5)
    }

    @Test func aPinchMovesTheZoomWithTheFingersAndSettlesPastItsThresholds() {
        #expect(zoom.progress(pinch: 1, from: 0) == 0)
        #expect(abs(zoom.progress(pinch: 1 / zoom.pageScale, from: 0) - 1) < 0.0001)
        #expect(zoom.progress(pinch: 0.1, from: 0) == 1)
        #expect(zoom.progress(pinch: 1, from: 1) == 1)
        #expect(abs(zoom.progress(pinch: zoom.pageScale, from: 1)) < 0.0001)
        #expect(Zoom.settles(pinch: 0.8, from: 0) == 1)
        #expect(Zoom.settles(pinch: 0.9, from: 0) == 0)
        #expect(Zoom.settles(pinch: 1.2, from: 1) == 0)
        #expect(Zoom.settles(pinch: 1.1, from: 1) == 1)
    }
}
