extension Comparable {
    /// The value kept within `range`: its bounds where it falls outside.
    func clamped(to range: ClosedRange<Self>) -> Self {
        min(range.upperBound, max(range.lowerBound, self))
    }
}
