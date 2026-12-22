import Observation
import SwiftUI

/// Two adjacent page indices bracketing a continuous scroll `page` and the interpolation fraction
/// between them (`0...1`).
struct PageSegment {
    let low: Int
    let high: Int
    let fraction: CGFloat
}

/// Horizontal offset and bottom inset for a floating pane-kind toolbar (such as `SharedKeyBar`)
/// when visible at a continuous scroll position: stationary (`x == 0`) while swiping between
/// adjacent panes that both show it, and tracking the edge of a pane that shows it when swiping to
/// or from one that doesn't.
struct ToolbarPlacement: Equatable {
    let x: CGFloat
    let bottom: CGFloat
}

/// Live horizontal scroll page, map visibility, and the word to place the floating overlays again
/// for `PaneNavigator`, isolated in its own `@Observable` box so 120 Hz scroll updates redraw only
/// `LayoutMapIndicator` and `PaneStripHighlight` and never re-evaluate mounted pane views,
/// `SharedPaneBar`, or `SharedKeyBar`.
@MainActor
@Observable
final class PaneScroll {
    /// How long the map stays visible after scrolling or switching settles.
    private static let dwell = Duration.milliseconds(900)

    var page: CGFloat
    var mapped = false
    @ObservationIgnored private var fading: Task<Void, Never>?
    @ObservationIgnored var onOverlaysChanged: (() -> Void)?
    /// The lens a finger on the strip slides the pages with.
    @ObservationIgnored let lens = PaneLens()

    init(page: CGFloat) {
        self.page = page
    }

    /// Clamps `raw` to valid page bounds and writes `page` only when it actually changes.
    func setPage(_ raw: CGFloat, count: Int) {
        let clamped = raw.clamped(to: 0...CGFloat(max(0, count - 1)))
        if page != clamped { page = clamped }
    }

    /// Has the pager place the bottom bar and the toolbar again: what they're placed by changed.
    func overlaysChanged() {
        onOverlaysChanged?()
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

    /// Linearly interpolates between adjacent values in `values` at continuous scroll `page`,
    /// reading only the two it falls between.
    static func interpolate<Values: RandomAccessCollection<CGFloat>>(
        _ values: Values,
        at page: CGFloat
    ) -> CGFloat where Values.Index == Int {
        guard let segment = segment(at: page, count: values.count) else { return 0 }
        return values[segment.low] + (values[segment.high] - values[segment.low]) * segment.fraction
    }

    /// Computes horizontal offset and bottom inset for a shared pane-kind toolbar at continuous
    /// scroll `page` across pages of `width`, or `nil` when hidden: stays fixed (`x == 0`) between
    /// adjacent panes that both carry a toolbar, and slides with the owning pane's edge across a
    /// boundary to a pane without one. Reads only the two offsets `page` falls between.
    static func toolbarPlacement<Offsets: RandomAccessCollection<CGFloat?>>(
        _ offsets: Offsets,
        at page: CGFloat,
        width: CGFloat
    ) -> ToolbarPlacement? where Offsets.Index == Int {
        guard let segment = segment(at: page, count: offsets.count) else { return nil }
        switch (offsets[segment.low], offsets[segment.high]) {
        case (let low?, let high?):
            let bottom = low + (high - low) * segment.fraction
            return ToolbarPlacement(x: 0, bottom: bottom)
        case (let low?, nil) where segment.fraction < 1:
            return ToolbarPlacement(x: -segment.fraction * width, bottom: low)
        case (nil, let high?) where segment.fraction > 0:
            return ToolbarPlacement(x: (1 - segment.fraction) * width, bottom: high)
        default:
            return nil
        }
    }
}
