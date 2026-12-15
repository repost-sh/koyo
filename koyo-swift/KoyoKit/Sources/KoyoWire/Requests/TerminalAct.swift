import Foundation

/// A terminal's grid, the daemon's `Size`: cells, and each cell's size in pixels.
package struct Grid: Codable, Hashable, Sendable {
    package var cols: Int
    package var rows: Int
    package var cellWidthPx: Int
    package var cellHeightPx: Int

    package init(cols: Int, rows: Int, cellWidthPx: Int, cellHeightPx: Int) {
        self.cols = cols
        self.rows = rows
        self.cellWidthPx = cellWidthPx
        self.cellHeightPx = cellHeightPx
    }

    enum CodingKeys: String, CodingKey {
        case cols, rows
        case cellWidthPx = "cell_width_px"
        case cellHeightPx = "cell_height_px"
    }
}

/// What the app does to a terminal (`koyo_phone::Act`).
package enum TerminalAct: Encodable, Hashable, Sendable {
    /// Attaches it in control, in the phone's grid; its screens come as frames.
    case attach(Grid)
    case type(String)
    /// A key the engine reads as a chord: `esc`, `tab`, `up`, `ctrl+c`, `alt+b`.
    case key(String)
    /// Pasted at the bottom of the screen, scrolled back there first.
    case paste(String)
    /// The wheel turned `rows` rows, negative being up into the history, over the cell at `col`
    /// and `row` of the grid drawn, as the Mac's wheel turns over a terminal.
    case wheel(rows: Int, col: Int, row: Int)
    /// A click at the cell at `col` and `row` of the grid drawn, as a tap on a program that tracks
    /// the mouse makes, as the Mac's click over a terminal.
    case click(col: Int, row: Int)
    case resize(Grid)
    /// Its text and ground where its program sets none, from now on: the pair of a Mac's look
    /// for the phone's appearance.
    case colors(TerminalColors)
    /// Lets it go; watched, it's watched still, and gives control back.
    case detach
    /// Watches it without taking control, as a card shows it: its screens come as frames, at
    /// the size another device leads, and it takes no keys.
    case watch
    /// Watches it no more.
    case unwatch
    case close

    package func encode(to encoder: any Encoder) throws {
        switch self {
        case .attach(let grid): try encoder.variant("attach", ["grid": grid])
        case .type(let text): try encoder.variant("type", ["text": text])
        case .key(let key): try encoder.variant("key", ["key": key])
        case .paste(let text): try encoder.variant("paste", ["text": text])
        case .wheel(let rows, let col, let row):
            try encoder.variant("wheel", ["rows": rows, "col": col, "row": row])
        case .click(let col, let row): try encoder.variant("click", ["col": col, "row": row])
        case .resize(let grid): try encoder.variant("resize", ["grid": grid])
        case .colors(let colors): try encoder.variant("colors", ["colors": colors])
        case .detach: try encoder.variant("detach")
        case .watch: try encoder.variant("watch")
        case .unwatch: try encoder.variant("unwatch")
        case .close: try encoder.variant("close")
        }
    }
}
