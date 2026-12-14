import Foundation

/// A device's key, which is its id: 64 hexadecimal digits, as the core writes it.
package struct DeviceKey: Codable, Hashable, Sendable {
    package let hex: String

    package init(hex: String) { self.hex = hex }

    package init(from decoder: any Decoder) throws {
        hex = try decoder.singleValueContainer().decode(String.self)
    }

    package func encode(to encoder: any Encoder) throws {
        var container = encoder.singleValueContainer()
        try container.encode(hex)
    }
}
