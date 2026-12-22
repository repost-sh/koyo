import KoyoWire
import SwiftUI
import Testing

@testable import KoyoKit

/// The spaces' marks on the home bar's line (`SpaceMarks.along`).
@MainActor
@Suite struct SpaceMarksTests {
    /// The marks of `count` spaces.
    private func marks(_ count: Int) -> SpaceMarks {
        let mark = SpaceMarks.Mark(id: .every, name: nil, activity: Activity())
        return SpaceMarks(marks: Array(repeating: mark, count: count), shown: nil) { _ in }
    }

    @Test func aFewStandLooseMoreCloseUpAndTooManyLeaveTheLine() throws {
        let onAnIPhone = { (count: Int, beside: CGFloat) in
            marks(count).along(402, beside: beside)?.apart
        }
        #expect(onAnIPhone(2, 97) == Metrics.SpaceMark.loose)
        let five = try #require(onAnIPhone(5, 97))
        #expect(five < Metrics.SpaceMark.loose && five > Metrics.SpaceMark.tight)
        #expect(onAnIPhone(5, 49) == Metrics.SpaceMark.loose, "one ring leaves more room")
        #expect(onAnIPhone(12, 97) == nil)
    }
}
