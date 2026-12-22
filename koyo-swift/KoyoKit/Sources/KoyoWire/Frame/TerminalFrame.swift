import Foundation
import Synchronization

/// A color of the packed frame: red, green and blue.
package struct RGB: Hashable, Sendable {
    package let red: UInt8
    package let green: UInt8
    package let blue: UInt8

    package init(red: UInt8, green: UInt8, blue: UInt8) {
        self.red = red
        self.green = green
        self.blue = blue
    }
}

/// A terminal's screen as the core packs it, version 2 (`koyo_phone.h`, `KOYO_PHONE_UPDATE_FRAME`):
/// read here so a renderer draws it without the engine. A frame carries only the rows that changed
/// since the one before it, and reads over that one's screen. Every number is little-endian.
package struct TerminalFrame: Hashable, Sendable {
    /// The format this reader reads; a frame of another is refused.
    package static let version: UInt16 = 2

    /// The stamp the next row read takes.
    private static let stamps = Atomic<UInt64>(0)
    /// Monotonic identity per decoded frame so same-value equality short-circuits in O(1).
    private static let ids = Atomic<UInt64>(0)

    package struct Flags: OptionSet, Hashable, Sendable {
        package let rawValue: UInt8
        package init(rawValue: UInt8) { self.rawValue = rawValue }

        /// Another device leads the size: the grid is its, which the renderer scales to fit.
        package static let leadsElsewhere = Flags(rawValue: 1)
        package static let altScreen = Flags(rawValue: 1 << 1)
        package static let mouseTracking = Flags(rawValue: 1 << 2)
        package static let hasCursor = Flags(rawValue: 1 << 3)
    }

    package struct Cursor: Hashable, Sendable {
        package enum Shape: UInt8, Sendable { case block, bar, underline, hollowBlock }

        package let col: Int
        package let row: Int
        package let shape: Shape
        package let flags: UInt8

        package var visible: Bool { flags & 1 != 0 }
        package var blinking: Bool { flags & 2 != 0 }
    }

    package struct Attributes: OptionSet, Hashable, Sendable {
        package let rawValue: UInt16
        package init(rawValue: UInt16) { self.rawValue = rawValue }

        package static let bold = Attributes(rawValue: 1)
        package static let italic = Attributes(rawValue: 1 << 1)
        package static let faint = Attributes(rawValue: 1 << 2)
        package static let blink = Attributes(rawValue: 1 << 3)
        package static let inverse = Attributes(rawValue: 1 << 4)
        package static let invisible = Attributes(rawValue: 1 << 5)
        package static let strikethrough = Attributes(rawValue: 1 << 6)
        package static let overline = Attributes(rawValue: 1 << 7)
        package static let selected = Attributes(rawValue: 1 << 8)
    }

    package enum Underline: UInt8, Sendable { case none, single, double, curly, dotted, dashed }

    /// A cell: its text, and whether it starts a character two cells wide. The cell after a
    /// wide one is its tail, with no text.
    package struct Cell: Hashable, Sendable {
        package let wide: Bool
        package let text: String
    }

    /// Cells side by side from `first`, all of one style; nil colors are the defaults.
    package struct Run: Hashable, Sendable {
        package let first: Int
        package let foreground: RGB?
        package let background: RGB?
        package let underlineColor: RGB?
        package let underline: Underline
        package let attributes: Attributes
        package let cells: [Cell]
    }

    package struct Row: Hashable, Sendable {
        package let flags: UInt8
        package let runs: [Run]
        /// Which reading of the row this is: a row its frame carried takes a new one, a row it
        /// didn't keeps the one before's, so a renderer builds again only rows whose stamp moved.
        package let stamp: UInt64
    }

    /// Unique identity for this decoded instance; excluded from content equality/hashing.
    package let id: UInt64
    package let host: DeviceKey
    package let terminal: String
    package let sequence: UInt64
    package let cols: Int
    package let rows: Int
    package let flags: Flags
    package let foreground: RGB
    package let background: RGB
    /// The colour its program paints most of the screen's sides in, nil where it paints them in
    /// none (`painted(of:cols:_:)`).
    package let painted: RGB?
    package let cursorColor: RGB?
    package let cursor: Cursor?
    package let title: String
    package let lines: [Row]
    /// The rows this frame carried, top to bottom.
    package let changed: [Int]

    package enum ReadError: Error, Equatable {
        case version(UInt16)
        case short(at: Int, needed: Int)
        case trailing(Int)
        case utf8(at: Int)
        case shape(UInt8)
        case underline(UInt8)
        /// It carries `carried` of its `rows` rows, and no screen of its grid came before it.
        case noScreenBefore(rows: Int, carried: Int)
        case row(Int)
    }

    /// Reads a frame that carries every row, as the first after a terminal is attached does.
    package init(packed: Data) throws {
        try self.init(packed: packed) { _, _ in nil }
    }

    /// Reads a frame over `before`, the screen the frame before it for the same terminal read as.
    package init(packed: Data, over before: TerminalFrame?) throws {
        try self.init(packed: packed) { _, _ in before }
    }

    /// Reads a frame over the screen `before` gives for its host and terminal.
    package init(packed: Data, over before: (DeviceKey, String) -> TerminalFrame?) throws {
        self = try packed.withUnsafeBytes { bytes in
            try TerminalFrame(packed: bytes, over: before)
        }
    }

    /// Reads a frame where its bytes are, as the core hands them, copying out only what it
    /// keeps, so they need last only the call: over the screen `before` gives for its host and
    /// terminal.
    package init(
        packed: UnsafeRawBufferPointer,
        over before: (DeviceKey, String) -> TerminalFrame?
    ) throws {
        var bytes = ByteReader(packed) { count, needed in
            ReadError.short(at: count, needed: needed)
        }
        let version = try bytes.u16()
        guard version == Self.version else { throw ReadError.version(version) }
        id = Self.ids.add(1, ordering: .relaxed).newValue
        host = DeviceKey(hex: try bytes.hex(32))
        terminal = try bytes.text()
        sequence = try bytes.u64()
        cols = Int(try bytes.u16())
        rows = Int(try bytes.u16())
        flags = Flags(rawValue: try bytes.u8())
        foreground = try bytes.rgb()
        background = try bytes.rgb()
        cursorColor = try bytes.color()
        if flags.contains(.hasCursor) {
            let col = Int(try bytes.u16())
            let row = Int(try bytes.u16())
            let shape = try bytes.u8()
            guard let known = Cursor.Shape(rawValue: shape) else { throw ReadError.shape(shape) }
            cursor = Cursor(col: col, row: row, shape: known, flags: try bytes.u8())
        } else {
            cursor = nil
        }
        title = try bytes.text()
        let carried = Int(try bytes.u16())
        var lines: [Row]
        if carried == rows {
            lines = Array(repeating: Row(flags: 0, runs: [], stamp: 0), count: rows)
        } else if let before = before(host, terminal), before.cols == cols, before.rows == rows {
            lines = before.lines
        } else {
            throw ReadError.noScreenBefore(rows: rows, carried: carried)
        }
        var changed: [Int] = []
        changed.reserveCapacity(carried)
        for _ in 0..<carried {
            let index = Int(try bytes.u16())
            guard index < rows else { throw ReadError.row(index) }
            let rowFlags = try bytes.u8()
            let count = Int(try bytes.u16())
            var runs: [Run] = []
            runs.reserveCapacity(count)
            for _ in 0..<count { runs.append(try bytes.run()) }
            let stamp = Self.stamps.add(1, ordering: .relaxed).newValue
            lines[index] = Row(flags: rowFlags, runs: runs, stamp: stamp)
            changed.append(index)
        }
        self.lines = lines
        self.changed = changed
        painted = Self.painted(of: lines, cols: cols, foreground)
        guard bytes.left == 0 else { throw ReadError.trailing(bytes.left) }
    }

    package static func == (lhs: Self, rhs: Self) -> Bool {
        if lhs.id == rhs.id { return true }
        return lhs.sequence == rhs.sequence && lhs.cols == rhs.cols && lhs.rows == rhs.rows
            && lhs.flags == rhs.flags && lhs.foreground == rhs.foreground
            && lhs.background == rhs.background && lhs.cursorColor == rhs.cursorColor
            && lhs.cursor == rhs.cursor && lhs.host == rhs.host
            && lhs.terminal == rhs.terminal && lhs.title == rhs.title
            && lhs.changed == rhs.changed && lhs.lines == rhs.lines
    }

    package func hash(into hasher: inout Hasher) {
        hasher.combine(host)
        hasher.combine(terminal)
        hasher.combine(sequence)
        hasher.combine(cols)
        hasher.combine(rows)
        hasher.combine(flags)
        hasher.combine(foreground)
        hasher.combine(background)
        hasher.combine(cursorColor)
        hasher.combine(cursor)
        hasher.combine(title)
        hasher.combine(lines)
        hasher.combine(changed)
    }

    /// The screen's text, a line a row, a blank a space, each line's trailing blanks dropped:
    /// as the core's reference reader gives it.
    package var text: String {
        lines.map { row in
            var line = Array(repeating: " ", count: cols)
            for run in row.runs {
                for (offset, cell) in run.cells.enumerated() where run.first + offset < cols {
                    line[run.first + offset] = cell.text
                }
            }
            var joined = line.joined()
            while joined.last?.isWhitespace == true { joined.removeLast() }
            return joined
        }
        .joined(separator: "\n")
    }
}

/// The digits of a byte in hex, by its value.
private let hexDigits = Array("0123456789abcdef".utf8)

/// What a frame packs beyond numbers, read in order.
extension ByteReader where Failure == TerminalFrame.ReadError {
    fileprivate mutating func utf8(_ count: Int) throws(Failure) -> String {
        let start = at
        guard let text = String(validating: try take(count), as: UTF8.self) else {
            throw TerminalFrame.ReadError.utf8(at: start)
        }
        return text
    }

    /// `count` bytes, as two lowercase hex digits each, as a device's key is written.
    fileprivate mutating func hex(_ count: Int) throws(Failure) -> String {
        let bytes = try take(count)
        let digits = hexDigits
        return String(unsafeUninitializedCapacity: count * 2) { written in
            for (index, byte) in bytes.enumerated() {
                written[index * 2] = digits[Int(byte >> 4)]
                written[index * 2 + 1] = digits[Int(byte & 0x0f)]
            }
            return count * 2
        }
    }

    fileprivate mutating func text() throws(Failure) -> String { try utf8(Int(try u16())) }

    fileprivate mutating func rgb() throws(Failure) -> RGB {
        let three = try take(3)
        return RGB(red: three[0], green: three[1], blue: three[2])
    }

    /// A color: 0 for the default, then 3 ignored; or 1, then red, green and blue.
    fileprivate mutating func color() throws(Failure) -> RGB? {
        let given = try u8()
        let rgb = try rgb()
        return given == 1 ? rgb : nil
    }

    fileprivate mutating func run() throws(Failure) -> TerminalFrame.Run {
        let first = Int(try u16())
        let count = Int(try u16())
        let foreground = try color()
        let background = try color()
        let underlineColor = try color()
        let underline = try u8()
        guard let known = TerminalFrame.Underline(rawValue: underline) else {
            throw TerminalFrame.ReadError.underline(underline)
        }
        let attributes = TerminalFrame.Attributes(rawValue: try u16())
        var cells: [TerminalFrame.Cell] = []
        cells.reserveCapacity(count)
        for _ in 0..<count {
            let head = try u8()
            cells.append(
                TerminalFrame.Cell(wide: head & 0x80 != 0, text: try utf8(Int(head & 0x7f)))
            )
        }
        return TerminalFrame.Run(
            first: first,
            foreground: foreground,
            background: background,
            underlineColor: underlineColor,
            underline: known,
            attributes: attributes,
            cells: cells
        )
    }
}
