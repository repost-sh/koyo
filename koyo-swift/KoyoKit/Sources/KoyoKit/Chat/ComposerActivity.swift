import SwiftUI

/// The composer's edge while the chat works, adapted from the Mac's `chat/composer/activity.rs`
/// for the Liquid Glass composer's continuous rounded rectangle: a soft stretch of light glides
/// clockwise round the glass rim from the send button's corner, fading in as work starts and out
/// as it ends. With Reduce Motion on, the rim brightens softly all round and holds still once
/// faded in. While idle, no timeline runs.
struct ComposerActivity: View {
    let working: Bool
    var cornerRadius: CGFloat = 28

    /// How fast the line goes round, in points a second (`SPEED` on the Mac).
    static let speed: Double = 110
    /// How long it takes to fade in and out (`FADE_IN`, `FADE_OUT` on the Mac).
    static let fadeIn: TimeInterval = 0.7
    static let fadeOut: TimeInterval = 1.1
    /// Length, peak opacity, and stroke width tuned to read cleanly along Liquid Glass's rim.
    static let lineLength: CGFloat = 140
    static let linePeak: Double = 0.45
    static let lineWidth: CGFloat = 1.5
    /// How many stretches the line is drawn in, each faded by `sin(πt)²`.
    static let pieces = 32
    /// Opacity of the steady rim under Reduce Motion.
    static let stillAlpha: Double = 0.14
    /// Extra margin past `fadeIn`/`fadeOut` before pausing the settle timer.
    private static let settleMargin: TimeInterval = 0.05

    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.liveAnimations) private var live
    @State private var fade = ComposerFade(coming: fadeIn, going: fadeOut)
    @State private var setOff = Date.now
    @State private var active = false
    @State private var fading = false
    @State private var settleTask: Task<Void, Never>?
    @State private var track: ComposerTrack?

    var body: some View {
        Group {
            if active {
                let stepping = live && (reduceMotion ? fading : true)
                TimelineView(.animation(minimumInterval: 1 / 30, paused: !stepping)) { context in
                    Canvas { graphics, size in
                        draw(in: &graphics, size: size, at: context.date)
                    }
                }
            }
        }
        .onGeometryChange(for: CGSize.self, of: \.size) { size in
            guard size.width > 0, size.height > 0 else { return }
            track = ComposerTrack(
                rect: CGRect(origin: .zero, size: size),
                cornerRadius: cornerRadius,
                inset: Self.lineWidth / 2
            )
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
        .onAppear {
            if working { sync(working: true) }
        }
        .onChange(of: working) { _, now in
            sync(working: now)
        }
        .onDisappear {
            settleTask?.cancel()
            settleTask = nil
        }
    }

    private func sync(working now: Bool) {
        let timestamp = Date.now
        if now, fade.level(at: timestamp) <= 0 {
            setOff = timestamp
        }
        let changed = fade.set(now, at: timestamp)
        guard changed || (now && !active) else { return }
        settleTask?.cancel()
        if now {
            active = true
            fading = true
            settleTask = Task {
                try? await Task.sleep(for: .seconds(Self.fadeIn + Self.settleMargin))
                guard !Task.isCancelled else { return }
                fading = false
            }
        } else if active {
            fading = true
            settleTask = Task {
                try? await Task.sleep(for: .seconds(Self.fadeOut + Self.settleMargin))
                guard !Task.isCancelled else { return }
                fading = false
                active = false
            }
        }
    }

    private func draw(in graphics: inout GraphicsContext, size: CGSize, at date: Date) {
        let level = fade.level(at: date)
        guard level > 0, size.width > 0, size.height > 0 else { return }
        let base = colorScheme == .dark ? Color.white : Color.black
        let current =
            track
            ?? ComposerTrack(
                rect: CGRect(origin: .zero, size: size),
                cornerRadius: cornerRadius,
                inset: Self.lineWidth / 2
            )
        if reduceMotion {
            graphics.stroke(
                current.path,
                with: .color(base.opacity(Self.stillAlpha * level)),
                lineWidth: Self.lineWidth
            )
            return
        }
        guard current.perimeter > 0 else { return }
        let travelled = CGFloat(Self.speed * max(0, date.timeIntervalSince(setOff)))
        let span = min(1, Self.lineLength / current.perimeter)
        let direction: CGFloat = current.clockwise ? 1 : -1
        let head = current.sendButtonFraction + direction * (travelled / current.perimeter)
        let pieceSpan = span / CGFloat(Self.pieces)
        let stroke = StrokeStyle(lineWidth: Self.lineWidth, lineCap: .butt, lineJoin: .round)
        for at in 0..<Self.pieces {
            let start = head - direction * (span - pieceSpan * CGFloat(at))
            let end = start + direction * pieceSpan
            let middle = (Double(at) + 0.5) / Double(Self.pieces)
            let sine = sin(.pi * middle)
            let color = base.opacity(Self.linePeak * level * sine * sine)
            let low = ComposerTrack.wrap(min(start, end))
            let high = ComposerTrack.wrap(max(start, end))
            if low <= high {
                graphics.stroke(
                    current.path.trimmedPath(from: low, to: high),
                    with: .color(color),
                    style: stroke
                )
            } else {
                graphics.stroke(
                    current.path.trimmedPath(from: low, to: 1),
                    with: .color(color),
                    style: stroke
                )
                graphics.stroke(
                    current.path.trimmedPath(from: 0, to: high),
                    with: .color(color),
                    style: stroke
                )
            }
        }
    }
}

/// Smoothstep fade matching `koyo-rs/koyo/src/fade.rs`: eases from 0 to 1 over `coming` and back
/// over `going`, turning midway from wherever it had got to rather than jumping.
struct ComposerFade: Equatable, Sendable {
    let coming: TimeInterval
    let going: TimeInterval
    private(set) var isOn = false
    private var changedSince: Date?
    private var changedFrom: Double = 0

    init(coming: TimeInterval, going: TimeInterval) {
        self.coming = coming
        self.going = going
    }

    private var span: TimeInterval { isOn ? coming : going }

    func level(at now: Date) -> Double {
        guard let since = changedSince else { return 0 }
        let progress = span <= 0 ? 1.0 : (now.timeIntervalSince(since) / span).clamped(to: 0...1)
        let eased = progress * progress * (3 - 2 * progress)
        let target = isOn ? 1.0 : 0.0
        return changedFrom + (target - changedFrom) * eased
    }

    @discardableResult
    mutating func set(_ on: Bool, at now: Date) -> Bool {
        guard on != isOn else { return false }
        changedFrom = level(at: now)
        isOn = on
        changedSince = now
        return true
    }

    func changing(at now: Date) -> Bool {
        guard let since = changedSince else { return false }
        return now < since.addingTimeInterval(span)
    }
}

/// The continuous rounded-rectangle path of the Liquid Glass composer, with its perimeter,
/// winding direction, and the normalized fraction of the bottom-right send-button corner.
struct ComposerTrack {
    let path: Path
    let perimeter: CGFloat
    let clockwise: Bool
    let sendButtonFraction: CGFloat

    init(rect: CGRect, cornerRadius: CGFloat, inset: CGFloat) {
        let insetRect = rect.insetBy(dx: inset, dy: inset)
        let width = max(0, insetRect.width)
        let height = max(0, insetRect.height)
        let maxRadius = min(width, height) / 2
        let radius = (cornerRadius - inset).clamped(to: 0...maxRadius)
        let shape = RoundedRectangle(cornerRadius: radius, style: .continuous)
        let path = shape.path(
            in: CGRect(origin: insetRect.origin, size: CGSize(width: width, height: height))
        )
        self.path = path
        self.perimeter = max(0, 2 * (width + height) - (8 - 2 * .pi) * radius)
        let center = CGPoint(x: insetRect.midX, y: insetRect.midY)
        let first = path.trimmedPath(from: 0, to: 0.01).currentPoint ?? center
        let second = path.trimmedPath(from: 0, to: 0.05).currentPoint ?? center
        let cross =
            (first.x - center.x) * (second.y - center.y)
            - (first.y - center.y) * (second.x - center.x)
        self.clockwise = cross >= 0
        self.sendButtonFraction = Self.bottomRightFraction(of: path)
    }

    /// Normalizes `fraction` into `[0, 1)`.
    static func wrap(_ fraction: CGFloat) -> CGFloat {
        let remainder = fraction.truncatingRemainder(dividingBy: 1)
        return remainder < 0 ? remainder + 1 : remainder
    }

    /// The path fraction whose point maximizes `x + y`, the midpoint of the bottom-right corner.
    private static func bottomRightFraction(of path: Path) -> CGFloat {
        let samples = 32
        var best: CGFloat = 0
        var bestScore = -CGFloat.greatestFiniteMagnitude
        for index in 0..<samples {
            let fraction = CGFloat(index) / CGFloat(samples)
            guard let point = path.trimmedPath(from: 0, to: max(0.0001, fraction)).currentPoint
            else {
                continue
            }
            let score = point.x + point.y
            if score > bestScore {
                bestScore = score
                best = fraction
            }
        }
        return best
    }
}
