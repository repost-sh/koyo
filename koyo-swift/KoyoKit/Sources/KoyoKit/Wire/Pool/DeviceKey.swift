import Foundation

/// A device's key, which is its id: 64 hexadecimal digits, as the core writes it.
public struct DeviceKey: Codable, Hashable, Sendable {
    public let hex: String

    public init(hex: String) { self.hex = hex }

    public init(from decoder: any Decoder) throws {
        hex = try decoder.singleValueContainer().decode(String.self)
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.singleValueContainer()
        try container.encode(hex)
    }
}
