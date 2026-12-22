extension TerminalFrame {
    /// The colour more than half of the cells down both sides of `lines` are painted in, `cols`
    /// wide, over a terminal whose text is `foreground`; nil where none is. A program that paints
    /// its whole screen paints its sides, while a status bar or a row picked out takes a cell or
    /// two of them. A row's runs go from left to right, so its first and its last are its sides.
    static func painted(of lines: [Row], cols: Int, _ foreground: RGB) -> RGB? {
        var painted: [RGB: Int] = [:]
        for line in lines {
            if let left = line.runs.first, left.first == 0, let color = left.painted(foreground) {
                painted[color, default: 0] += 1
            }
            if let right = line.runs.last, right.first + right.cells.count == cols,
                let color = right.painted(foreground)
            {
                painted[color, default: 0] += 1
            }
        }
        return painted.first { $0.value > lines.count }?.key
    }
}

extension TerminalFrame.Run {
    /// What its cells are painted in, over a terminal whose text is `foreground`: its background,
    /// or, inverse, its text's colour; nil on the terminal's own background.
    package func painted(_ foreground: RGB) -> RGB? {
        attributes.contains(.inverse) ? self.foreground ?? foreground : background
    }
}
