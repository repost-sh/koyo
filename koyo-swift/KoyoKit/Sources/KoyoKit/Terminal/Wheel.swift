import UIKit

/// The wheel a finger dragging up and down a terminal turns, as the Mac turns a terminal's
/// (`koyo-term`'s `scroll_wheel`): over the cell the drag set out from, a row for each cell's
/// height the finger goes, down turning it up into the history, and what falls short of a row
/// kept for the next move.
struct Wheel {
    /// The cell the drag set out from, which the wheel turns over.
    let col: Int
    let row: Int
    private let height: CGFloat
    /// The points moved since the last whole row, up into the history being negative.
    private var rest: CGFloat = 0

    /// The wheel over the cell under `point`, of a grid `cols` by `rows` drawn in cells `cell`
    /// from the view's top left.
    init(over point: CGPoint, cell: CellMetrics, cols: Int, rows: Int) {
        col = Int(point.x / cell.width).clamped(to: 0...max(0, cols - 1))
        row = Int(point.y / cell.height).clamped(to: 0...max(0, rows - 1))
        height = cell.height
    }

    /// The rows the finger going `points` down turns it, up into the history being negative.
    mutating func turn(_ points: CGFloat) -> Int {
        rest -= points
        let rows = (rest / height).rounded(.towardZero)
        rest -= rows * height
        return Int(rows)
    }
}

/// How a flick glides on once the finger lets go, as a scroll view's does: from the speed it let
/// go at, slowing at the normal deceleration rate each millisecond, until what's left of it is
/// under a point.
struct Glide {
    /// Points a second, down being positive, as the finger let go.
    let speed: CGFloat

    private static let rate = UIScrollView.DecelerationRate.normal.rawValue

    /// How far it has gone `time` seconds after the finger let go.
    func distance(after time: TimeInterval) -> CGFloat {
        left(after: 0) - left(after: time)
    }

    /// Whether it has stopped `time` seconds after the finger let go.
    func isOver(after time: TimeInterval) -> Bool {
        abs(left(after: time)) < 1
    }

    /// How far it has yet to go `time` seconds after the finger let go.
    private func left(after time: TimeInterval) -> CGFloat {
        speed * pow(Self.rate, CGFloat(time) * 1000) / (1000 * -log(Self.rate))
    }
}
