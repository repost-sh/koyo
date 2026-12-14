import SwiftUI

/// A tab's panes as the Mac lays them out, which the phone shows one at a time: a pane, or a
/// split of parts side by side (`horizontal`) or one over the other (`vertical`), each with its
/// share of the room. The phone moves through them in the layout's order, left to right and top
/// to bottom, and draws the layout to scale in its map.
indirect enum PaneLayout<Pane: Hashable>: Hashable {
    case pane(Pane)
    case split(Axis, [Part])

    /// A part of a split: its share of the split's room, and what's in it.
    struct Part: Hashable {
        let share: Double
        let layout: PaneLayout
    }

    /// Its panes in the order a swipe moves through them.
    var panes: [Pane] {
        switch self {
        case .pane(let pane): [pane]
        case .split(_, let parts): parts.flatMap(\.layout.panes)
        }
    }

    /// The pane a swipe to the left moves to from `pane`; nil from the last.
    func after(_ pane: Pane) -> Pane? {
        let panes = panes
        guard let at = panes.firstIndex(of: pane), at + 1 < panes.count else { return nil }
        return panes[at + 1]
    }

    /// The pane a swipe to the right moves to from `pane`; nil from the first.
    func before(_ pane: Pane) -> Pane? {
        let panes = panes
        guard let at = panes.firstIndex(of: pane), at > 0 else { return nil }
        return panes[at - 1]
    }

    /// Where each pane sits in `room`, drawn to scale: each part of a split gets its share of the
    /// split's room along its axis.
    func frames(in room: CGRect) -> [(pane: Pane, frame: CGRect)] {
        switch self {
        case .pane(let pane):
            return [(pane, room)]
        case .split(let axis, let parts):
            let whole = parts.reduce(0) { $0 + $1.share }
            guard whole > 0 else { return [] }
            var start = axis == .horizontal ? room.minX : room.minY
            return parts.flatMap { part -> [(pane: Pane, frame: CGRect)] in
                let length = (axis == .horizontal ? room.width : room.height) * part.share / whole
                let frame =
                    axis == .horizontal
                    ? CGRect(x: start, y: room.minY, width: length, height: room.height)
                    : CGRect(x: room.minX, y: start, width: room.width, height: length)
                start += length
                return part.layout.frames(in: frame)
            }
        }
    }

    /// The pane shown once `closed` is closed while it showed: the one after it, else the one
    /// before; nil when it was the last.
    func shownAfterClosing(_ closed: Pane) -> Pane? {
        after(closed) ?? before(closed)
    }
}

extension PaneLayout: Sendable where Pane: Sendable {}

extension PaneLayout.Part: Sendable where Pane: Sendable {}
