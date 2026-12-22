/// The font size a pinch comes to, in whole points: as many times the size it set out from as the
/// fingers are further apart. A size holds until the fingers are clearly past halfway to the next,
/// so a finger that trembles there doesn't turn it back and forth, and at either end of the sizes
/// the fingers turning back change it at once, however far past the end they went.
struct FontPinch {
    /// The sizes it goes through: down to the smallest a terminal is drawn in, and up to Settings'
    /// largest.
    private static let sizes =
        Double(CellMetrics.smallest)...Preferences.fontSizes.upperBound

    private var size: Double
    /// The size at no spread, from which the fingers' spread is counted.
    private var origin: Double

    /// How far from a size, in points, the fingers go before the next takes over.
    private static let hold = 0.6

    init(from size: Double) {
        self.size = size
        origin = size
    }

    /// The fingers are `scale` times as far apart as they set out: the size they come to, nil while
    /// the last one holds.
    mutating func spread(to scale: Double) -> Double? {
        let reached = (origin * scale).clamped(to: Self.sizes)
        origin = reached / scale
        guard abs(reached - size) >= Self.hold else { return nil }
        size = reached.rounded()
        return size
    }
}
