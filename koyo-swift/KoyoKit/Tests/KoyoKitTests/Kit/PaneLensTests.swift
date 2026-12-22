import CoreGraphics
import Testing

@testable import KoyoKit

/// The lens over a tab's strip: what a finger on it comes to, stepped at the display's pace.
@MainActor
struct PaneLensTests {
    private let lens = PaneLens()
    private let pager = Pager()

    /// What the pager was told: where to show the pages, and where they came to rest.
    private final class Pager {
        var shown: CGFloat = 0
        var landed: [Int] = []
    }

    init() {
        lens.onSlide = { [pager] place in pager.shown = place }
        lens.onLand = { [pager] in pager.landed.append(Int(pager.shown.rounded())) }
    }

    /// `seconds` of the display's frames.
    private func pass(_ seconds: Double) {
        for _ in 0..<Int(seconds * 120) { lens.step(1 / 120) }
    }

    private func drag(to page: CGFloat, away: Bool = false) {
        lens.move(to: page, away: away, dragged: true)
    }

    @Test func aQuickTouchIsATapAndLeavesThePagesToThePager() {
        lens.press(at: 2, showing: 0)
        pass(PaneLens.hold / 2)
        #expect(pager.shown == 0 && lens.lift > 0)
        #expect(lens.release() == 2)
        pass(1)
        #expect(pager.shown == 0 && pager.landed.isEmpty && lens.lift == 0)
    }

    @Test func thePagesSlideWithTheFingerAndRestOnTheOneItsLetGoOn() {
        lens.press(at: 0, showing: 0)
        drag(to: 0.5)
        pass(0.6)
        #expect(abs(pager.shown - 0.5) < 0.01 && pager.landed.isEmpty)
        drag(to: 1.8)
        pass(0.6)
        #expect(lens.hovered == 2)
        #expect(lens.release() == nil && lens.hovered == nil)
        pass(1)
        #expect(pager.shown == 2 && pager.landed == [2] && lens.lift == 0)
    }

    @Test func aFingerHeldBringsThePageUnderItAndTakenAwayGivesTheirsBack() {
        lens.press(at: 2, showing: 0)
        pass(PaneLens.hold + 0.8)
        #expect(abs(pager.shown - 2) < 0.01 && lens.hovered == 2)
        drag(to: 2, away: true)
        pass(0.1)
        #expect(lens.release() == nil)
        pass(1)
        #expect(pager.shown == 0 && pager.landed == [0])
    }

    @Test func aFingerBackOnTheStripBeforeThePagesRestTakesThemFromWhereTheyAre() {
        lens.press(at: 0, showing: 0)
        drag(to: 2)
        pass(0.08)
        _ = lens.release()
        let caught = pager.shown
        lens.press(at: 1, showing: caught)
        pass(0.05)
        #expect(pager.shown == caught && caught > 0 && caught < 2)
        #expect(lens.release() == nil && pager.landed.isEmpty)
        pass(1)
        #expect(pager.shown == 1 && pager.landed == [1])
    }

    @Test func pagesTakenFromTheLensAreThePagersWhenTheFingerLifts() {
        lens.press(at: 0, showing: 0)
        drag(to: 1.5)
        pass(0.2)
        lens.stop()
        let left = pager.shown
        #expect(lens.release() == nil)
        pass(1)
        #expect(pager.shown == left && pager.landed.isEmpty)
    }

    @Test func aPagerOnItsWayKeepsItsPages() {
        lens.maySlide = { false }
        lens.press(at: 1, showing: 0)
        drag(to: 2)
        pass(0.5)
        #expect(pager.shown == 0 && lens.release() == 2)
    }

    @Test func aPageHoldsStillWhileTheFingerIsNearItsMiddle() {
        let shown = [0, 0.1, 0.5, 0.9, 1, 1.5].map { PaneLens.shown(at: $0) }
        #expect(shown == [0, 0, 0.5, 1, 1, 1.5])
    }
}
