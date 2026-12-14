import Foundation

@testable import KoyoWire

/// What the phone's core said, captured by `phone_host fixtures` (koyo-rs/koyo-host/examples)
/// from a real host each time `script/phone test` runs, in the folder it names to the tests as
/// KOYO_FIXTURES. Nothing here is written by hand, so a change in how the core writes a value
/// fails these tests the run it lands.
enum Fixtures {
    struct Missing: Error, CustomStringConvertible {
        var description: String {
            "KOYO_FIXTURES names no folder: script/phone test captures the core's fixtures and names them"
        }
    }

    static func data(_ name: String) throws -> Data {
        guard let folder = ProcessInfo.processInfo.environment["KOYO_FIXTURES"] else {
            throw Missing()
        }
        return try Data(contentsOf: URL(filePath: folder).appending(path: name))
    }

    static func decode<T: Decodable>(_ type: T.Type, _ name: String) throws -> T {
        try JSONDecoder().decode(T.self, from: data(name))
    }

    /// The frames a screen was captured as, each its `u32` little-endian length and its bytes,
    /// from the last that carried every row.
    static func frames(_ name: String) throws -> [Data] {
        let bytes = try data("\(name).bin")
        var frames: [Data] = []
        var at = bytes.startIndex
        while at + 4 <= bytes.endIndex {
            let length = bytes[at..<at + 4].reversed().reduce(0) { $0 << 8 | Int($1) }
            frames.append(bytes[at + 4..<at + 4 + length])
            at += 4 + length
        }
        return frames
    }

    /// The screen a capture's frames read as, each over the one before.
    static func screen(_ name: String) throws -> TerminalFrame {
        var screen: TerminalFrame?
        for frame in try frames(name) {
            screen = try TerminalFrame(packed: frame, over: screen)
        }
        guard let screen else { throw Missing() }
        return screen
    }

    /// A JSON file as Foundation reads it, to compare with what Swift writes.
    static func json(_ name: String) throws -> Any {
        try JSONSerialization.jsonObject(with: data(name))
    }
}
