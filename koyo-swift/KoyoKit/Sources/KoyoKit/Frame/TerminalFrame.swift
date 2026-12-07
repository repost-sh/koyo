import Foundation

/// A color of the packed frame: red, green and blue.
public struct RGB: Hashable, Sendable {
    public let red: UInt8
    public let green: UInt8
    public let blue: UInt8

    public init(red: UInt8, green: UInt8, blue: UInt8) {
        self.red = red
        self.green = green
        self.blue = blue
    }
}

/// A terminal's screen as the core packs it, version 1 (`koyo_phone.h`, `KOYO_PHONE_UPDATE_FRAME`):
/// read here so a renderer draws it without the engine. Every number is little-endian.
public struct TerminalFrame: Hashable, Sendable {
    /// The format this reader reads; a frame of another is refused.
    public static let version: UInt16 = 1

    public struct Flags: OptionSet, Hashable, Sendable {
        public let rawValue: UInt8
        public init(rawValue: UInt8) { self.rawValue = rawValue }

        /// Another device leads the size: the grid is its, which the renderer scales to fit.
        public static let leadsElsewhere = Flags(rawValue: 1)
        public static let altScreen = Flags(rawValue: 1 << 1)
        public static let mouseTracking = Flags(rawValue: 1 << 2)
        public static let hasCursor = Flags(rawValue: 1 << 3)
    }

    public struct Cursor: Hashable, Sendable {
        public enum Shape: UInt8, Sendable { case block, bar, underline, hollowBlock }

        public let col: Int
        public let row: Int
        public let shape: Shape
        public let flags: UInt8

        public var visible: Bool { flags & 1 != 0 }
        public var blinking: Bool { flags & 2 != 0 }
    }

    public struct Attributes: OptionSet, Hashable, Sendable {
        public let rawValue: UInt16
        public init(rawValue: UInt16) { self.rawValue = rawValue }

        public static let bold = Attributes(rawValue: 1)
        public static let italic = Attributes(rawValue: 1 << 1)
        public static let faint = Attributes(rawValue: 1 << 2)
        public static let blink = Attributes(rawValue: 1 << 3)
        public static let inverse = Attributes(rawValue: 1 << 4)
        public static let invisible = Attributes(rawValue: 1 << 5)
        public static let strikethrough = Attributes(rawValue: 1 << 6)
        public static let overline = Attributes(rawValue: 1 << 7)
        public static let selected = Attributes(rawValue: 1 << 8)
    }

    public enum Underline: UInt8, Sendable { case none, single, double, curly, dotted, dashed }

    /// A cell: its text, and whether it starts a character two cells wide. The cell after a
    /// wide one is its tail, with no text.
    public struct Cell: Hashable, Sendable {
        public let wide: Bool
        public let text: String
    }

    /// Cells side by side from `first`, all of one style; nil colors are the defaults.
    public struct Run: Hashable, Sendable {
        public let first: Int
        public let foreground: RGB?
        public let background: RGB?
        public let underlineColor: RGB?
        public let underline: Underline
        public let attributes: Attributes
        public let cells: [Cell]
    }

    public struct Row: Hashable, Sendable {
        public let flags: UInt8
        public let runs: [Run]
    }

    public let host: DeviceKey
    public let terminal: String
    public let sequence: UInt64
    public let cols: Int
    public let rows: Int
    public let flags: Flags
    public let foreground: RGB
    public let background: RGB
    public let cursorColor: RGB?
    public let cursor: Cursor?
    public let title: String
    public let lines: [Row]

    public enum ReadError: Error, Equatable {
        case version(UInt16)
        case short(at: Int, needed: Int)
        case trailing(Int)
        case utf8(at: Int)
        case shape(UInt8)
        case underline(UInt8)
    }

    public init(packed: Data) throws {
        var bytes = Reader(bytes: [UInt8](packed))
        let version = try bytes.u16()
        guard version == Self.version else { throw ReadError.version(version) }
        host = DeviceKey(hex: try bytes.take(32).map { String(format: "%02x", $0) }.joined())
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
        var lines: [Row] = []
        lines.reserveCapacity(rows)
        for _ in 0..<rows {
            let rowFlags = try bytes.u8()
            let count = Int(try bytes.u16())
            var runs: [Run] = []
            runs.reserveCapacity(count)
            for _ in 0..<count { runs.append(try bytes.run()) }
            lines.append(Row(flags: rowFlags, runs: runs))
        }
        self.lines = lines
        guard bytes.at == bytes.bytes.count else { throw ReadError.trailing(bytes.bytes.count - bytes.at) }
    }

    /// The screen's text, a line a row, a blank a space, each line's trailing blanks dropped:
    /// as the core's reference reader gives it.
    public var text: String {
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

/// Reads the packed bytes in order.
private struct Reader {
    let bytes: [UInt8]
    var at = 0

    mutating func take(_ count: Int) throws -> ArraySlice<UInt8> {
        guard at + count <= bytes.count else {
            throw TerminalFrame.ReadError.short(at: bytes.count, needed: at + count)
        }
        defer { at += count }
        return bytes[at..<at + count]
    }

    mutating func u8() throws -> UInt8 { try take(1).first ?? 0 }

    mutating func u16() throws -> UInt16 {
        let pair = try take(2)
        return UInt16(pair[pair.startIndex]) | UInt16(pair[pair.startIndex + 1]) << 8
    }

    mutating func u64() throws -> UInt64 {
        try take(8).reversed().reduce(UInt64(0)) { $0 << 8 | UInt64($1) }
    }

    mutating func utf8(_ count: Int) throws -> String {
        let start = at
        guard let text = String(bytes: try take(count), encoding: .utf8) else {
            throw TerminalFrame.ReadError.utf8(at: start)
        }
        return text
    }

    mutating func text() throws -> String { try utf8(Int(try u16())) }

    mutating func rgb() throws -> RGB {
        let three = try take(3)
        return RGB(red: three[three.startIndex], green: three[three.startIndex + 1], blue: three[three.startIndex + 2])
    }

    /// A color: 0 for the default, then 3 ignored; or 1, then red, green and blue.
    mutating func color() throws -> RGB? {
        let given = try u8()
        let rgb = try rgb()
        return given == 1 ? rgb : nil
    }

    mutating func run() throws -> TerminalFrame.Run {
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
            cells.append(TerminalFrame.Cell(wide: head & 0x80 != 0, text: try utf8(Int(head & 0x7f))))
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
