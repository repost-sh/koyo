import SwiftUI

/// A message's bubble, rounded, as the Mac draws it (`chat/bubble.rs`): with a tail out of its foot on
/// the side of who said it, where it `points`.
struct BubbleShape: Shape {
    let points: HorizontalEdge?

    func path(in rect: CGRect) -> Path {
        typealias Chat = Metrics.Chat
        let corners = Chat.bubbleCorners
        var path = Path(
            roundedRect: rect,
            cornerRadius: corners,
            style: .circular
        )
        guard let points else { return path }
        let side = points == .leading ? rect.minX : rect.maxX
        let out: CGFloat = points == .leading ? -1 : 1
        func at(_ outward: CGFloat, _ up: CGFloat) -> CGPoint {
            CGPoint(x: side + outward * out, y: rect.maxY - up)
        }
        let across = corners - Chat.tailIn
        let foot = corners - (corners * corners - across * across).squareRoot()
        var tail = Path()
        tail.move(to: at(0, corners))
        tail.addLine(to: at(0, Chat.tailUp))
        tail.addQuadCurve(to: at(Chat.tail, 0), control: at(0, 1.5))
        tail.addQuadCurve(to: at(-Chat.tailIn, foot), control: at(-2, 0))
        tail.closeSubpath()
        path = path.union(tail)
        return path
    }
}
