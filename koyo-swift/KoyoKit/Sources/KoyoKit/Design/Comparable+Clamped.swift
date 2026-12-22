extension Comparable {
    /// The value kept within `range`: its bounds where it falls outside.
    func clamped(to range: ClosedRange<Self>) -> Self {
        min(range.upperBound, max(range.lowerBound, self))
    }
}

extension BinaryFloatingPoint {
    /// A way from 0 to 1 eased at both ends, held at them outside.
    var eased: Self {
        let way = clamped(to: 0...1)
        return way * way * (3 - 2 * way)
    }
}
