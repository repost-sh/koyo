import Foundation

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
        guard let folder = ProcessInfo.processInfo.environment["KOYO_FIXTURES"] else { throw Missing() }
        return try Data(contentsOf: URL(filePath: folder).appending(path: name))
    }

    static func decode<T: Decodable>(_ type: T.Type, _ name: String) throws -> T {
        try JSONDecoder().decode(T.self, from: data(name))
    }

    /// A JSON file as Foundation reads it, to compare with what Swift writes.
    static func json(_ name: String) throws -> Any {
        try JSONSerialization.jsonObject(with: data(name))
    }
}
