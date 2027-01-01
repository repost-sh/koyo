import SwiftUI

/// An open-bottom 250-degree usage gauge icon whose arc fills and needle points to `share`
/// (`0...1`), matching the Mac sidebar foot's `usage_gauge` (`ring.rs`).
struct UsageGauge: View, @MainActor Animatable {
    var share: Double
    let color: Color
    let line: CGFloat

    var animatableData: Double {
        get { share }
        set { share = newValue }
    }

    private static let startDegrees: Double = 145
    private static let sweepDegrees: Double = 250

    var body: some View {
        let clamped = share.clamped(to: 0...1)
        Canvas { context, size in
            let side = min(size.width, size.height)
            let center = CGPoint(x: size.width / 2, y: size.height * 0.52)
            let radius = side * 0.36
            let arcStyle = StrokeStyle(lineWidth: line, lineCap: .round)

            let track = arc(center: center, radius: radius, sweep: Self.sweepDegrees)
            context.stroke(track, with: .style(.quaternary), style: arcStyle)

            if clamped > 0 {
                let fill = arc(center: center, radius: radius, sweep: Self.sweepDegrees * clamped)
                context.stroke(fill, with: .color(color), style: arcStyle)
            }

            let needleLength = side * 0.24
            let angle = Angle.degrees(Self.startDegrees + Self.sweepDegrees * clamped).radians
            let tip = CGPoint(
                x: center.x + needleLength * cos(angle),
                y: center.y + needleLength * sin(angle)
            )
            var needle = Path()
            needle.move(to: center)
            needle.addLine(to: tip)
            context.stroke(
                needle,
                with: .color(color),
                style: StrokeStyle(lineWidth: line * 0.9, lineCap: .round)
            )

            let hubDiameter = line * 1.5
            let hubRect = CGRect(
                x: center.x - hubDiameter / 2,
                y: center.y - hubDiameter / 2,
                width: hubDiameter,
                height: hubDiameter
            )
            context.fill(Path(ellipseIn: hubRect), with: .color(color))
        }
    }

    private func arc(center: CGPoint, radius: CGFloat, sweep: Double) -> Path {
        Path { path in
            path.addArc(
                center: center,
                radius: radius,
                startAngle: .degrees(Self.startDegrees),
                endAngle: .degrees(Self.startDegrees + sweep),
                clockwise: false
            )
        }
    }
}
