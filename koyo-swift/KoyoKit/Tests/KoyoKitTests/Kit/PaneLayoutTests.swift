import CoreGraphics
import SwiftUI
import Testing

@testable import KoyoKit

/// A tab's panes as the phone moves through them one at a time: in the layout's order, left to
/// right and top to bottom; drawn to scale in its map; and after the one showing is closed, the
/// one after it, else the one before.
struct PaneLayoutTests {
    /// A column `a`, then a column split into `b` over `c`, a third and two thirds across.
    private let layout = PaneLayout.split(
        .horizontal,
        [
            .init(share: 1, layout: .pane("a")),
            .init(
                share: 2,
                layout: .split(
                    .vertical,
                    [
                        .init(share: 1, layout: .pane("b")),
                        .init(share: 1, layout: .pane("c")),
                    ]
                )
            ),
        ]
    )

    @Test func aSwipeMovesThroughThePanesInTheLayoutsOrder() {
        #expect(layout.panes == ["a", "b", "c"])
        #expect(layout.after("a") == "b" && layout.after("b") == "c" && layout.after("c") == nil)
        #expect(layout.before("c") == "b" && layout.before("a") == nil)
        #expect(PaneLayout.pane("a").panes == ["a"])
    }

    @Test func theMapDrawsEachPaneToScale() {
        let frames = layout.frames(in: CGRect(x: 0, y: 0, width: 60, height: 40))
        #expect(frames.map(\.pane) == ["a", "b", "c"])
        #expect(
            frames.map(\.frame) == [
                CGRect(x: 0, y: 0, width: 20, height: 40),
                CGRect(x: 20, y: 0, width: 40, height: 20),
                CGRect(x: 20, y: 20, width: 40, height: 20),
            ]
        )
    }

    @Test func theInfoIsTheLastPageAtTheFarRightOfTheMap() {
        let tab = PaneLayout.split(
            .vertical,
            [
                .init(share: 1, layout: .pane(TabPane.pane(4))),
                .init(share: 1, layout: .pane(.pane(7))),
            ]
        )
        #expect(tab.withInfo.panes == [.pane(.pane(4)), .pane(.pane(7)), .info])
        #expect(PaneLayout.pane(TabPane.pane(4)).withInfo.panes == [.pane(.pane(4)), .info])
        let frames = tab.withInfo.frames(in: CGRect(x: 0, y: 0, width: 100, height: 40))
        let info = frames[2].frame
        #expect(info.maxX == 100 && info.height == 40, "the info isn't a column at the right")
        #expect(frames.dropLast().allSatisfy { $0.frame.maxX <= info.minX })
    }

    @Test func closingThePaneShowingShowsTheOneAfterElseTheOneBefore() {
        #expect(layout.shownAfterClosing("a") == "b")
        #expect(layout.shownAfterClosing("c") == "b")
        #expect(PaneLayout.pane("a").shownAfterClosing("a") == nil)
    }
}
