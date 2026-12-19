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

/// What a terminal text selection snaps to (`koyo_phone::SelectUnit`).
package enum SelectUnit: String, Encodable, Hashable, Sendable {
    case cell
    case word
    case line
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
    /// Selects text from `(anchorCol, anchorRow)` to `(headCol, headRow)` snapped to `unit`.
    case select(anchorCol: Int, anchorRow: Int, headCol: Int, headRow: Int, unit: SelectUnit)
    /// Clears any active text selection on the terminal.
    case clearSelection
    /// Copies the active selection's unwrapped text, answered with `Answer.text`.
    case copy
    /// Makes this phone's view lead the terminal's size and theme without writing to its program.
    case lead
    case resize(Grid)
    /// Its text and ground where its program sets none, from now on: the pair of a Mac's look
    /// for the phone's appearance.
    case colors(TerminalColors)
    /// Lets it go; watched, it's watched still, and gives control back.
    case detach
    /// Watches it without taking control, as a split tab keeps each of its terminals: its screens
    /// come as frames, at the size another device leads, and it takes no keys.
    case watch
    /// Watches it no more.
    case unwatch
    case close

    /// Whether this act runs purely on the local VT thread with no network RPC.
    package var isLocal: Bool {
        switch self {
        case .select, .clearSelection, .copy, .colors: true
        default: false
        }
    }

    private struct Selection: Encodable {
        let anchorCol: Int
        let anchorRow: Int
        let headCol: Int
        let headRow: Int
        let unit: SelectUnit

        private enum CodingKeys: String, CodingKey {
            case anchorCol = "anchor_col"
            case anchorRow = "anchor_row"
            case headCol = "head_col"
            case headRow = "head_row"
            case unit
        }
    }

    package func encode(to encoder: any Encoder) throws {
        switch self {
        case .attach(let grid): try encoder.variant("attach", ["grid": grid])
        case .type(let text): try encoder.variant("type", ["text": text])
        case .key(let key): try encoder.variant("key", ["key": key])
        case .paste(let text): try encoder.variant("paste", ["text": text])
        case .wheel(let rows, let col, let row):
            try encoder.variant("wheel", ["rows": rows, "col": col, "row": row])
        case .click(let col, let row): try encoder.variant("click", ["col": col, "row": row])
        case .select(let anchorCol, let anchorRow, let headCol, let headRow, let unit):
            try encoder.variant(
                "select",
                Selection(
                    anchorCol: anchorCol,
                    anchorRow: anchorRow,
                    headCol: headCol,
                    headRow: headRow,
                    unit: unit
                )
            )
        case .clearSelection: try encoder.variant("clear_selection")
        case .copy: try encoder.variant("copy")
        case .lead: try encoder.variant("lead")
        case .resize(let grid): try encoder.variant("resize", ["grid": grid])
        case .colors(let colors): try encoder.variant("colors", ["colors": colors])
        case .detach: try encoder.variant("detach")
        case .watch: try encoder.variant("watch")
        case .unwatch: try encoder.variant("unwatch")
        case .close: try encoder.variant("close")
        }
    }
}
