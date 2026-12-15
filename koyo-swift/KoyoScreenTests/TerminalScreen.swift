import Foundation

@testable import KoyoKit
@testable import KoyoWire

/// A terminal's screen as its host packs it for the phone, `lines` from its top in the default
/// colours, for a terminal page to draw: what a person typed and what printed.
enum TerminalScreen {
    /// The screen of `terminal` on `host`, `cols` wide, holding `lines`.
    static func frame(
        of terminal: String,
        on host: DeviceKey,
        cols: Int,
        lines: [String]
    ) throws
        -> TerminalFrame
    {
        var out: [UInt8] = []
        func u16(_ value: Int) { out += [UInt8(value & 0xff), UInt8(value >> 8)] }
        u16(Int(TerminalFrame.version))
        out += stride(from: 0, to: host.hex.count, by: 2).compactMap { at in
            let start = host.hex.index(host.hex.startIndex, offsetBy: at)
            return UInt8(host.hex[start..<host.hex.index(start, offsetBy: 2)], radix: 16)
        }
        u16(terminal.utf8.count)
        out += Array(terminal.utf8)
        out += [UInt8](repeating: 0, count: 8)
        u16(cols)
        u16(lines.count)
        out.append(0)
        out += [255, 255, 255, 0, 0, 0, 0, 0, 0, 0]
        u16(0)
        u16(lines.count)
        for (index, text) in lines.enumerated() {
            u16(index)
            out.append(0)
            u16(1)
            u16(0)
            u16(text.count)
            out += [UInt8](repeating: 0, count: 13)
            u16(0)
            for character in text {
                let bytes = Array(String(character).utf8)
                out.append(UInt8(bytes.count))
                out += bytes
            }
        }
        return try TerminalFrame(packed: Data(out))
    }
}
