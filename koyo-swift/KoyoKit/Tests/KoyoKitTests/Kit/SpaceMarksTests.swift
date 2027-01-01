import KoyoWire
import SwiftUI
import Testing

@testable import KoyoKit

/// The spaces carousel windowing on the home bar (`SpaceMarks.window`).
@MainActor
@Suite struct SpaceMarksTests {
    /// The marks of `count` spaces, with `shown` active.
    private func marks(_ count: Int, shown: Int = 0) -> SpaceMarks {
        let items = (0..<count).map { index in
            SpaceMarks.Mark(
                id: .space(UInt64(index + 1)),
                name: "Space \(index + 1)",
                activity: Activity()
            )
        }
        return SpaceMarks(marks: items, shown: items[shown].id) { _ in }
    }

    @Test func showsAllWhenTheyFitAndSlidesCarouselWindowWhenMoreExist() {
        let few = marks(3, shown: 1).window(in: 402, beside: Metrics.Home.barButton)
        #expect(few.range == 0..<3)
        #expect(!few.hasBefore && !few.hasAfter)
        #expect(few.apart == Metrics.SpaceMark.loose)

        let manyStart = marks(20, shown: 0).window(in: 402, beside: Metrics.Home.barButton)
        #expect(manyStart.range.lowerBound == 0)
        #expect(manyStart.range.count < 20)
        #expect(!manyStart.hasBefore && manyStart.hasAfter)

        let manyMid = marks(20, shown: 10).window(in: 402, beside: Metrics.Home.barButton)
        #expect(manyMid.range.contains(10))
        #expect(manyMid.hasBefore && manyMid.hasAfter)

        let manyEnd = marks(20, shown: 19).window(in: 402, beside: Metrics.Home.barButton)
        #expect(manyEnd.range.upperBound == 20)
        #expect(manyEnd.hasBefore && !manyEnd.hasAfter)
    }
}
