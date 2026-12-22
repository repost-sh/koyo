import SwiftUI

/// A ring filled `share` of the way round from its top in `color`, over a quiet whole one, its
/// line, `line` wide, centred on the edge of the room it's given: how full a conversation is, how
/// much of its week an account has used.
struct RingGauge: View {
    let share: Double
    let color: Color
    let line: CGFloat

    var body: some View {
        ZStack {
            Circle().stroke(.quaternary, lineWidth: line)
            Circle()
                .trim(from: 0, to: share.clamped(to: 0...1))
                .stroke(color, style: StrokeStyle(lineWidth: line, lineCap: .round))
                .rotationEffect(.degrees(-90))
        }
    }
}
