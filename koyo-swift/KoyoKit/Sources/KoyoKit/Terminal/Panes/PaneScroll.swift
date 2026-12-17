import Observation
import SwiftUI

/// Two adjacent page indices bracketing a continuous scroll `page` and the interpolation fraction
/// between them (`0...1`).
struct PageSegment {
    let low: Int
    let high: Int
    let fraction: CGFloat
}

/// Live horizontal scroll page, map visibility, and bar-offset bridge for `PaneNavigator`,
/// isolated in its own `@Observable` box so 120 Hz scroll updates redraw only `LayoutMapIndicator`
/// and `PaneStripHighlight` and never re-evaluate mounted pane views or `SharedPaneBar`.
@MainActor
@Observable
final class PaneScroll {
    /// How long the map stays visible after scrolling or switching settles.
    private static let dwell = Duration.milliseconds(900)

    var page: CGFloat
    var mapped = false
    @ObservationIgnored private var fading: Task<Void, Never>?
    @ObservationIgnored var barOffsets: [CGFloat] = []
    @ObservationIgnored var onBarOffsetsChanged: (() -> Void)?

    init(page: CGFloat) {
        self.page = page
    }

    /// Clamps `raw` to valid page bounds and writes `page` only when it actually changes.
    func setPage(_ raw: CGFloat, count: Int) {
        let clamped = raw.clamped(to: 0...CGFloat(max(0, count - 1)))
        if page != clamped { page = clamped }
    }

    /// Updates cached per-pane bottom bar offsets and repositions the hosted bar if attached.
    func updateBarOffsets(_ offsets: [CGFloat]) {
        guard offsets != barOffsets else { return }
        barOffsets = offsets
        onBarOffsetsChanged?()
    }

    /// Reveals `LayoutMap`, optionally scheduling its fade-out after `dwell`.
    func showMap(fadingAfter: Bool) {
        fading?.cancel()
        fading = nil
        if !mapped {
            withAnimation(.easeOut(duration: 0.14)) { mapped = true }
        }
        if fadingAfter { scheduleFade() }
    }

    /// Schedules `LayoutMap` to fade out once `dwell` elapses after scrolling settles.
    func scheduleFade() {
        fading?.cancel()
        fading = Task {
            try? await Task.sleep(for: Self.dwell)
            guard !Task.isCancelled else { return }
            withAnimation(.easeOut(duration: 0.28)) { mapped = false }
        }
    }

    /// Computes the clamped adjacent page segment for `page` across `count` pages.
    static func segment(at page: CGFloat, count: Int) -> PageSegment? {
        guard count > 0 else { return nil }
        let clamped = page.clamped(to: 0...CGFloat(count - 1))
        let low = Int(floor(clamped))
        let high = min(low + 1, count - 1)
        return PageSegment(low: low, high: high, fraction: clamped - CGFloat(low))
    }

    /// Linearly interpolates between adjacent values in `values` at continuous scroll `page`.
    static func interpolate(_ values: [CGFloat], at page: CGFloat) -> CGFloat {
        guard let segment = segment(at: page, count: values.count) else { return 0 }
        return values[segment.low] + (values[segment.high] - values[segment.low]) * segment.fraction
    }
}
