import CoreGraphics

/// Pure swipe math and neighbor visibility rules for the deck of repositories (`SpaceLevels`).
enum RepoDeck {
    /// How many seconds of horizontal swipe velocity carry a release toward the next card.
    static let flickHorizon: CGFloat = 0.15

    /// Where `translation` from `start` moves the deck across `count` repositories, clamping with
    /// rubber-band room past either end.
    static func swipeOffset(
        from start: CGFloat,
        translation: CGFloat,
        step: CGFloat,
        count: Int
    ) -> CGFloat {
        guard step > 0 else { return start }
        let last = CGFloat(max(0, count - 1))
        return (start - translation / step).clamped(to: -0.4...(last + 0.4))
    }

    /// Which repository index the deck settles on after a swipe from `start` released at `current`
    /// with horizontal `velocity`, at most one card away from `start`.
    static func settleTarget(
        from start: CGFloat,
        current: CGFloat,
        velocity: CGFloat,
        step: CGFloat,
        count: Int
    ) -> CGFloat {
        let base = start.rounded()
        let carried = step > 0 ? current - (velocity * flickHorizon) / step : current
        let last = CGFloat(max(0, count - 1))
        return carried.rounded().clamped(to: (base - 1)...(base + 1)).clamped(to: 0...last)
    }

    /// Whether a neighbor card at `index` is close enough to `anchor` to appear on screen.
    static func shows(index: Int, anchor: Int, zooming: Bool) -> Bool {
        zooming || (-2...2).contains(index - anchor)
    }
}
