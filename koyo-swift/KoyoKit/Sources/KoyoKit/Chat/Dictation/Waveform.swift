import SwiftUI

/// How loud what a dictation heard is, a dot each piece and a bar the louder it was, the newest
/// coming in on the trailing side and pushing the rest along, over as long as it lasts, while it
/// records.
struct Waveform: View {
    let dictation: Dictation
    @State private var newest = Date.now
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        let levels = dictation.levels
        let moves = dictation.stage == .locked && !reduceMotion
        TimelineView(.animation(minimumInterval: 1 / 60, paused: !moves)) { context in
            Canvas { graphics, size in
                let piece = levels.last?.seconds ?? 0
                let come =
                    moves && piece > 0
                    ? (context.date.timeIntervalSince(newest) / piece).clamped(to: 0...1) : 1
                graphics.fill(Self.bars(of: levels, in: size, come: come), with: .foreground)
            }
        }
        .onChange(of: dictation.seconds) { newest = .now }
        .accessibilityHidden(true)
    }

    /// The bars from the trailing side, the newest `come` of the way in and the rest as far short of
    /// their places.
    private static func bars(of levels: [Level], in size: CGSize, come: Double) -> Path {
        let dot = Metrics.Recorder.dot
        let step = Metrics.Recorder.dotStep
        var bars = Path()
        var x = size.width - dot + step * (1 - come)
        for level in levels.reversed() {
            guard x > -dot else { break }
            let height = dot + (Metrics.Recorder.loudest - dot) * level.loudness
            let bar = CGRect(x: x, y: (size.height - height) / 2, width: dot, height: height)
            bars.addRoundedRect(in: bar, cornerSize: CGSize(width: dot / 2, height: dot / 2))
            x -= step
        }
        return bars
    }
}
